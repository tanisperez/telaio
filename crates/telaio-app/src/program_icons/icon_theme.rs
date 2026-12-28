//! The icon themes of Linux, as the specification of freedesktop.org looks them up.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{data_folders, read, value};

/// The theme every application installs its icon in.
const COMMON: &str = "hicolor";

/// The theme of the desktop, with the ones it takes the missing icons from.
#[derive(Debug, Default)]
pub(super) struct IconTheme {
    themes: Vec<Theme>,
    /// Where the icons without a theme are.
    loose: Vec<PathBuf>,
}

#[derive(Debug, Default)]
struct Theme {
    /// The same theme may have a part in several places.
    roots: Vec<PathBuf>,
    folders: Vec<Folder>,
}

/// A folder of a theme: `48x48/apps`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder {
    path: String,
    /// The sides of its icons, in pixels.
    least: u32,
    most: u32,
}

impl IconTheme {
    pub fn of_the_desktop() -> Self {
        let mut places: Vec<PathBuf> = dirs::home_dir()
            .map(|home| home.join(".icons"))
            .into_iter()
            .collect();
        places.extend(data_folders().iter().map(|folder| folder.join("icons")));
        let mut theme = Self::new(&name(), &places);
        theme.loose = vec!["/usr/share/pixmaps".into()];
        theme
    }

    fn new(name: &str, places: &[PathBuf]) -> Self {
        let mut pending = vec![name.to_string()];
        let mut names: Vec<String> = Vec::new();
        let mut themes = Vec::new();
        while !pending.is_empty() {
            let name = pending.remove(0);
            // The common one goes last, and a theme may name itself.
            if name == COMMON || names.contains(&name) {
                continue;
            }
            let (theme, parents) = Theme::read(&name, places);
            pending.extend(parents);
            themes.push(theme);
            names.push(name);
        }
        themes.push(Theme::read(COMMON, places).0);
        Self {
            themes,
            loose: Vec::new(),
        }
    }

    /// The file of an icon, the one that needs the least change to be of `pixels`.
    pub fn find(&self, name: &str, pixels: u32) -> Option<PathBuf> {
        // Some entries write the extension.
        let name = [".png", ".svg", ".xpm"]
            .iter()
            .find_map(|end| name.strip_suffix(end))
            .unwrap_or(name);
        if name.is_empty() || name.contains('/') {
            return None;
        }
        self.themes
            .iter()
            .find_map(|theme| theme.find(name, pixels))
            .or_else(|| {
                let loose = self.loose.iter();
                loose.flat_map(|folder| files(folder, name)).next()
            })
    }
}

impl Theme {
    /// A theme and the names of the ones it inherits from.
    fn read(name: &str, places: &[PathBuf]) -> (Self, Vec<String>) {
        let roots: Vec<PathBuf> = places
            .iter()
            .map(|place| place.join(name))
            .filter(|root| root.is_dir())
            .collect();
        let index = roots
            .iter()
            .find_map(|root| read(root.join("index.theme")))
            .unwrap_or_default();
        let list = |key| {
            value(&index, "Icon Theme", key)
                .into_iter()
                .flat_map(|list| list.split(','))
                .map(|word| word.trim().to_string())
                .filter(|word| !word.is_empty())
                .collect::<Vec<String>>()
        };
        let folders = list("Directories")
            .into_iter()
            .chain(list("ScaledDirectories"))
            .filter_map(|path| Folder::read(&index, path))
            .collect();
        (Self { roots, folders }, list("Inherits"))
    }

    fn find(&self, name: &str, pixels: u32) -> Option<PathBuf> {
        let mut folders: Vec<&Folder> = self.folders.iter().collect();
        folders.sort_by_key(|folder| folder.distance(pixels));
        folders.into_iter().find_map(|folder| {
            let roots = self.roots.iter();
            roots
                .flat_map(|root| files(&root.join(&folder.path), name))
                .next()
        })
    }
}

impl Folder {
    fn read(index: &str, path: String) -> Option<Self> {
        let number = |key| value(index, &path, key).and_then(|text| text.parse::<u32>().ok());
        let size = number("Size")?;
        let (least, most) = match value(index, &path, "Type") {
            Some("Scalable") => (
                number("MinSize").unwrap_or(size),
                number("MaxSize").unwrap_or(size),
            ),
            _ => (size, size),
        };
        let scale = number("Scale").unwrap_or(1);
        Some(Self {
            least: least.saturating_mul(scale),
            most: most.saturating_mul(scale),
            path,
        })
    }

    /// How far it is from `pixels`. One drawn for that size goes first, then the ones that fit any,
    /// then the larger ones, and the smaller ones last: they would be blurred.
    fn distance(&self, pixels: u32) -> (u8, u32) {
        if self.least == pixels && self.most == pixels {
            (0, 0)
        } else if (self.least..=self.most).contains(&pixels) {
            (1, 0)
        } else if self.least > pixels {
            (2, self.least - pixels)
        } else {
            (3, pixels - self.most)
        }
    }
}

/// The files an icon may be in, the ones that exist.
fn files(folder: &Path, name: &str) -> impl Iterator<Item = PathBuf> + use<> {
    ["svg", "png", "svgz"]
        .map(|end| folder.join(format!("{name}.{end}")))
        .into_iter()
        .filter(|path| path.is_file())
}

/// The name of the theme the desktop uses.
fn name() -> String {
    let config = dirs::config_dir().unwrap_or_default();
    let kde = |file: &str| {
        let text = read(config.join(file))?;
        value(&text, "Icons", "Theme").map(str::to_string)
    };
    let gtk = || {
        let text = read(config.join("gtk-3.0/settings.ini"))?;
        value(&text, "Settings", "gtk-icon-theme-name").map(str::to_string)
    };
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    match desktop.split(':').any(|name| name == "KDE") {
        true => kde("kdeglobals")
            .or_else(|| kde("kdedefaults/kdeglobals"))
            .unwrap_or_else(|| "breeze".into()),
        false => gsettings().or_else(gtk).unwrap_or_else(|| "Adwaita".into()),
    }
}

/// The theme of GNOME and of the desktops that follow it.
fn gsettings() -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let name = text.trim().trim_matches('\'');
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;

    use pretty_assertions::assert_eq;

    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn an_icon_comes_from_the_theme_then_from_its_parents_then_from_the_common_one() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path();
        write(
            root,
            &[
                (
                    "dark/index.theme",
                    "[Icon Theme]\nInherits=light,dark\nDirectories=apps/16\n\n[apps/16]\nSize=16\n",
                ),
                ("dark/apps/16/files.svg", ""),
                (
                    "light/index.theme",
                    "[Icon Theme]\nInherits=hicolor\nDirectories=apps/16\n\n[apps/16]\nSize=16\n",
                ),
                ("light/apps/16/files.svg", ""),
                ("light/apps/16/mail.svg", ""),
                (
                    "hicolor/index.theme",
                    "[Icon Theme]\nDirectories=48x48/apps,16x16/apps,scalable/apps\n\n\
                     [48x48/apps]\nSize=48\n[16x16/apps]\nSize=16\n\
                     [scalable/apps]\nSize=128\nType=Scalable\nMinSize=8\nMaxSize=512\n",
                ),
                ("hicolor/48x48/apps/app.png", ""),
                ("hicolor/16x16/apps/app.png", ""),
                ("hicolor/scalable/apps/app.svg", ""),
                ("hicolor/48x48/apps/mail.png", ""),
                ("hicolor/48x48/apps/large.png", ""),
            ],
        );
        let theme = IconTheme::new("dark", &[root.to_path_buf()]);
        let find = |name, pixels| {
            let path = theme.find(name, pixels)?;
            Some(path.strip_prefix(root).unwrap().display().to_string())
        };
        assert_eq!(find("files", 16).unwrap(), "dark/apps/16/files.svg");
        assert_eq!(find("mail", 16).unwrap(), "light/apps/16/mail.svg");
        assert_eq!(find("app", 16).unwrap(), "hicolor/16x16/apps/app.png");
        assert_eq!(find("app", 32).unwrap(), "hicolor/scalable/apps/app.svg");
        assert_eq!(
            find("large.png", 16).unwrap(),
            "hicolor/48x48/apps/large.png"
        );
        assert_eq!(find("none", 16), None);
        assert_eq!(find("../../secret", 16), None);
    }
}

//! The desktop entries of Linux: which icon the application of a running program has.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::{Program, data_folders, read, value};

/// What opens another program, or runs it. Its name says nothing of the application.
const RUNNERS: [&str; 16] = [
    "env", "sh", "bash", "dash", "zsh", "fish", "python", "perl", "ruby", "node", "java", "gjs",
    "electron", "flatpak", "sudo", "pkexec",
];
/// Where each application has a folder of its own.
const INSTALL_FOLDERS: [&str; 5] = [
    "/usr/lib/",
    "/usr/lib64/",
    "/usr/share/",
    "/usr/local/lib/",
    "/opt/",
];

/// The icons of the installed applications, by the names their programs may have.
#[derive(Debug, Default)]
pub(super) struct Applications {
    icons: HashMap<String, String>,
}

/// What an entry says, in the order in which it is trusted.
struct Entry {
    names: Vec<String>,
    icon: String,
    /// Left out of the menus, or a part of an application: the other entries go first.
    secondary: bool,
}

impl Applications {
    pub fn installed() -> Self {
        let mut seen = HashSet::new();
        let entries = data_folders()
            .into_iter()
            .filter_map(|folder| fs::read_dir(folder.join("applications")).ok())
            .flatten()
            .flatten()
            .filter_map(|file| {
                let name = file.file_name().into_string().ok()?;
                let id = name.strip_suffix(".desktop")?;
                // The entry of the user hides the one of the system.
                if !seen.insert(id.to_string()) {
                    return None;
                }
                parse(id, &read(file.path())?)
            })
            .collect();
        Self::new(entries)
    }

    fn new(mut entries: Vec<Entry>) -> Self {
        entries.sort_by_key(|entry| entry.secondary);
        let mut icons = HashMap::new();
        let most = entries.iter().map(|entry| entry.names.len()).max();
        // The program of any entry goes before the window or the id of another.
        for place in 0..most.unwrap_or(0) {
            for entry in &entries {
                if let Some(name) = entry.names.get(place).filter(|name| !name.is_empty()) {
                    icons
                        .entry(name.clone())
                        .or_insert_with(|| entry.icon.clone());
                }
            }
        }
        Self { icons }
    }

    /// The name of the icon of a program.
    pub fn icon_of(&self, program: &Program) -> Option<&str> {
        names_of(program)
            .iter()
            .find_map(|name| self.icons.get(name))
            .map(String::as_str)
    }
}

fn parse(id: &str, text: &str) -> Option<Entry> {
    let value = |key| value(text, "Desktop Entry", key);
    if value("Hidden") == Some("true") {
        return None;
    }
    let icon = value("Icon").filter(|icon| !icon.is_empty())?;
    let words = words(value("Exec").unwrap_or_default());
    let program = program(&words);
    // One of a single color, for a panel that paints it. The theme may have another one with the
    // name of the program.
    let icon = match icon.ends_with("-symbolic") {
        true => program.as_deref()?,
        false => icon,
    };
    Some(Entry {
        secondary: value("NoDisplay") == Some("true"),
        icon: icon.to_string(),
        names: vec![
            program.unwrap_or_default(),
            value("StartupWMClass").unwrap_or_default().to_lowercase(),
            id.to_lowercase(),
            // `org.kde.dolphin`
            match id.split('.').count() > 2 {
                true => id.rsplit('.').next().unwrap_or_default().to_lowercase(),
                false => String::new(),
            },
        ],
    })
}

/// The program the words of an `Exec` open in the end, `None` when they do not say.
fn program(words: &[String]) -> Option<String> {
    let first = file_name(words.first()?);
    let rest = &words[1..];
    match first.as_str() {
        "env" => {
            let start = rest
                .iter()
                .position(|word| !word.contains('=') && !word.starts_with('-'))?;
            program(&rest[start..])
        }
        "flatpak" => rest
            .iter()
            .find_map(|word| word.strip_prefix("--command="))
            .map(file_name),
        _ if is_runner(&first) => script(rest),
        _ => Some(first),
    }
}

/// The names a running program may have in an entry, the most certain first.
fn names_of(program: &Program) -> Vec<String> {
    let path = program.path.as_deref().unwrap_or_default();
    // A program that was updated while it runs.
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    let file = file_name(path);
    let mut names = Vec::new();
    if is_runner(&file) || is_runner(&program.name) {
        let words: Vec<String> = program
            .command
            .iter()
            .flat_map(|command| command.split_whitespace())
            .skip(1)
            .map(str::to_string)
            .collect();
        names.extend(script(&words));
        // `electron /usr/lib/code/app.asar`
        names.extend(words.iter().find_map(|word| install_folder(word)));
    } else {
        names.push(file);
        names.push(program.name.to_lowercase());
        names.extend(install_folder(path));
    }
    names.retain(|name| !name.is_empty());
    names
}

/// The script a runner is given: its first word that is not an option.
fn script(words: &[String]) -> Option<String> {
    let word = words.iter().find(|word| !word.starts_with('-'))?;
    // `sh -c "..."` runs a line, not a file.
    let line = words.first().is_some_and(|word| word == "-c") || word.contains(' ');
    (!line).then(|| {
        let name = file_name(word);
        match name.rsplit_once('.') {
            Some((name, "py" | "js" | "sh" | "pl" | "rb")) => name.to_string(),
            _ => name,
        }
    })
}

/// The folder an application was installed in: `libreoffice` for
/// `/usr/lib/libreoffice/program/soffice.bin`.
fn install_folder(path: &str) -> Option<String> {
    let inside = INSTALL_FOLDERS
        .iter()
        .find_map(|folder| path.strip_prefix(folder))?;
    let (folder, _) = inside.split_once('/')?;
    Some(folder.to_lowercase())
}

/// Whether it is one of [`RUNNERS`], with any version: `python3.14`, `electron39`.
fn is_runner(name: &str) -> bool {
    let name = name.trim_end_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
    RUNNERS.contains(&name)
}

fn file_name(path: impl AsRef<str>) -> String {
    let name = Path::new(path.as_ref()).file_name().unwrap_or_default();
    name.to_string_lossy().to_lowercase()
}

/// The words of `Exec`, without the fields (`%U`) that stand for what the caller passes.
fn words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => quoted = !quoted,
            '\\' if quoted => word.extend(letters.next()),
            '%' if !quoted => word.extend(letters.next().filter(|field| *field == '%')),
            letter if letter.is_whitespace() && !quoted => words.push(std::mem::take(&mut word)),
            letter => word.push(letter),
        }
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn entry(id: &str, lines: &str) -> Entry {
        parse(id, &format!("[Desktop Entry]\n{lines}\n")).unwrap()
    }

    fn running(name: &str, path: &str, command: &str) -> Program {
        Program {
            name: name.into(),
            path: (!path.is_empty()).then(|| path.into()),
            command: (!command.is_empty()).then(|| command.into()),
        }
    }

    fn installed() -> Applications {
        Applications::new(vec![
            entry(
                "brave-private",
                "Exec=brave --incognito\nIcon=private\nNoDisplay=true",
            ),
            entry("brave-browser", "Exec=/usr/bin/brave %U\nIcon=brave"),
            entry("org.kde.dolphin", "Exec=dolphin %u\nIcon=org.kde.dolphin"),
            entry(
                "libreoffice-writer",
                "Exec=libreoffice --writer %U\nIcon=libreoffice",
            ),
            entry("code", "Exec=env A=b /usr/bin/code --unity %F\nIcon=code"),
            entry("lutris", "Exec=python3 /usr/bin/lutris %U\nIcon=lutris"),
            entry("line", "Exec=sh -c \"brave --x\"\nIcon=line"),
            entry(
                "com.spotify.Client",
                "Exec=/usr/bin/flatpak run --branch=stable --command=spotify com.spotify.Client\nIcon=spotify",
            ),
        ])
    }

    #[test]
    fn a_program_has_the_icon_of_its_application() {
        let installed = installed();
        let icon = |name, path, command| {
            let program = running(name, path, command);
            installed.icon_of(&program).map(str::to_string)
        };
        assert_eq!(icon("brave", "/opt/brave-bin/brave", "").unwrap(), "brave");
        assert_eq!(icon("dolphin", "", "").unwrap(), "org.kde.dolphin");
        assert_eq!(
            icon(
                "soffice.bin",
                "/usr/lib/libreoffice/program/soffice.bin",
                ""
            )
            .unwrap(),
            "libreoffice"
        );
        assert_eq!(
            icon("brave", "/opt/brave-bin/brave (deleted)", "").unwrap(),
            "brave"
        );
        assert_eq!(
            icon("spotify", "/app/extra/share/spotify", "").unwrap(),
            "spotify"
        );
        assert_eq!(icon("cargo", "/usr/bin/cargo", "cargo build"), None);
    }

    #[test]
    fn what_runs_a_script_is_known_by_the_script() {
        let installed = installed();
        let icon = |name, path, command| {
            let program = running(name, path, command);
            installed.icon_of(&program).map(str::to_string)
        };
        assert_eq!(
            icon("lutris", "/usr/bin/python3.14", "python3 /usr/bin/lutris").unwrap(),
            "lutris"
        );
        assert_eq!(
            icon(
                "electron",
                "/usr/lib/electron39/electron",
                "electron /usr/lib/code/app.asar"
            )
            .unwrap(),
            "code"
        );
        assert_eq!(
            icon("python3", "/usr/bin/python3.14", "python3 server.py"),
            None
        );
        assert_eq!(icon("sh", "/usr/bin/bash", "sh -c brave"), None);
    }

    #[test]
    fn exec_is_split_as_the_desktops_do() {
        assert_eq!(words("a \"b c\" %U d%%"), ["a", "b c", "d%"]);
        assert_eq!(words(""), Vec::<String>::new());
    }

    #[test]
    fn an_icon_of_one_color_is_left_for_the_one_of_the_program() {
        let shell = entry(
            "org.kde.plasmashell",
            "Exec=/usr/bin/plasmashell\nIcon=plasma-symbolic",
        );
        assert_eq!(shell.icon, "plasmashell");
    }

    #[test]
    fn an_entry_without_an_icon_gives_none() {
        assert!(parse("x", "[Desktop Entry]\nExec=x\n").is_none());
        assert!(parse("x", "[Desktop Entry]\nExec=x\nIcon=x\nHidden=true\n").is_none());
    }
}

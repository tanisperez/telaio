//! The icon of a running program, as its application shows it in the menus of the system.
//!
//! On Linux it is the one of its desktop entry, looked up in the icon theme of the desktop. On
//! Windows it is the one inside its `.exe`, read from the file. Everything here reads files and
//! draws pictures: call it outside of the UI thread and keep what it gives.

mod desktop_entries;
mod exe;
mod icon_theme;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::{DevicePixels, RenderImage, SvgRenderer, SvgSize, size};
use image::imageops::{FilterType, resize};
use image::{Frame, ImageFormat, ImageReader, Limits, RgbaImage};

use desktop_entries::Applications;
use icon_theme::IconTheme;

/// The largest picture that is read, in bytes and in pixels of each side.
const FILE_MAX: u64 = 8 * 1024 * 1024;
const SIDE_MAX: u32 = 2048;

/// A running program, with what is known of it.
#[derive(Debug, Clone, Default)]
pub struct Program {
    /// The name of the process.
    pub name: String,
    /// Its file.
    pub path: Option<Arc<str>>,
    /// What it was opened with. It may hold passwords, so it is never logged.
    pub command: Option<Arc<str>>,
}

/// The icons of the programs of this computer, all of the same size.
pub struct ProgramIcons {
    pixels: u32,
    renderer: SvgRenderer,
    applications: Applications,
    theme: IconTheme,
    /// The ones already looked up, by the name of the icon or the file of the program.
    drawn: Mutex<HashMap<String, Option<Arc<RenderImage>>>>,
}

impl ProgramIcons {
    /// Reads the installed applications. The icons are squares of `pixels`, in pixels of the
    /// screen; `renderer` is `cx.svg_renderer()`.
    pub fn load(renderer: SvgRenderer, pixels: u32) -> Self {
        let (applications, theme) = match cfg!(target_os = "linux") {
            true => (Applications::installed(), IconTheme::of_the_desktop()),
            false => Default::default(),
        };
        Self {
            pixels: pixels.max(1),
            renderer,
            applications,
            theme,
            drawn: Mutex::default(),
        }
    }

    /// The size of the icons, in pixels of the screen.
    pub fn pixels(&self) -> u32 {
        self.pixels
    }

    /// The icon of a program, `None` when it has none of its own.
    pub fn find(&self, program: &Program) -> Option<Arc<RenderImage>> {
        let key = match cfg!(windows) {
            true => program.path.as_deref()?,
            false => self.applications.icon_of(program)?,
        };
        let drawn = || self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = drawn().get(key) {
            return known.clone();
        }
        let picture = match cfg!(windows) {
            true => self.inside(Path::new(key)),
            false => self.named(key),
        };
        let icon = picture.map(|picture| Arc::new(RenderImage::new([Frame::new(picture)])));
        drawn().insert(key.to_string(), icon.clone());
        icon
    }

    /// The icon inside an `.exe`.
    fn inside(&self, path: &Path) -> Option<RgbaImage> {
        let file = BufReader::new(File::open(path).ok()?);
        self.raster(&exe::icon(file, self.pixels)?, ImageFormat::Ico)
    }

    /// An icon by the name a desktop entry gives it, which may be a path.
    fn named(&self, name: &str) -> Option<RgbaImage> {
        let path = match Path::new(name) {
            path if path.is_absolute() => PathBuf::from(path),
            _ => self.theme.find(name, self.pixels)?,
        };
        let mut bytes = Vec::new();
        let file = File::open(&path).ok()?;
        file.take(FILE_MAX).read_to_end(&mut bytes).ok()?;
        match path.extension()?.to_str()? {
            "svg" | "svgz" => self.vector(&bytes),
            _ => self.raster(&bytes, image::guess_format(&bytes).ok()?),
        }
    }

    fn vector(&self, bytes: &[u8]) -> Option<RgbaImage> {
        let side = DevicePixels(self.pixels as i32);
        let svg = self.renderer.parse_svg(bytes).ok()?;
        let drawn = self
            .renderer
            .render_parsed(&svg, SvgSize::ExactSize(size(side, side)))
            .ok()?;
        // Already in the order gpui wants.
        RgbaImage::from_raw(self.pixels, self.pixels, drawn.as_bytes(0)?.to_vec())
    }

    fn raster(&self, bytes: &[u8], format: ImageFormat) -> Option<RgbaImage> {
        let mut limits = Limits::default();
        limits.max_image_width = Some(SIDE_MAX);
        limits.max_image_height = Some(SIDE_MAX);
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let mut picture = scaled(reader.decode().ok()?.into_rgba8(), self.pixels);
        // gpui draws BGRA.
        for pixel in picture.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(picture)
    }
}

/// A picture with sides of `side` pixels. What is transparent has no part in the colors, or the
/// edges would get a dark line.
fn scaled(mut picture: RgbaImage, side: u32) -> RgbaImage {
    if picture.dimensions() == (side, side) {
        return picture;
    }
    for pixel in picture.pixels_mut() {
        let alpha = u16::from(pixel.0[3]);
        for color in &mut pixel.0[..3] {
            *color = (u16::from(*color) * alpha / 255) as u8;
        }
    }
    let mut small = resize(&picture, side, side, FilterType::Triangle);
    for pixel in small.pixels_mut() {
        let alpha = u16::from(pixel.0[3]).max(1);
        for color in &mut pixel.0[..3] {
            *color = (u16::from(*color) * 255 / alpha).min(255) as u8;
        }
    }
    small
}

/// The folders with the data of the applications, the ones of the user first.
fn data_folders() -> Vec<PathBuf> {
    let system = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    let flatpak = dirs::data_dir().map(|data| data.join("flatpak/exports/share"));
    let mut folders: Vec<PathBuf> = Vec::new();
    let every = dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .chain(flatpak)
        .chain(["/var/lib/flatpak/exports/share".into()]);
    for folder in every.filter(|folder| folder.is_absolute()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// The value of `key` in the `[section]` of a file such as the desktop entries.
fn value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    section_lines(text, section)
        .find(|(found, _)| *found == key)
        .map(|(_, value)| value)
}

fn section_lines<'a>(text: &'a str, section: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.lines()
        .map(str::trim)
        .skip_while(move |line| {
            line.strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
                != Some(section)
        })
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use pretty_assertions::assert_eq;

    use super::{scaled, value};

    #[test]
    fn a_value_is_read_from_its_section() {
        let text = "[A]\nkey=1\n\n[B]\nkey = 2\nother=3\n[C]\nlast=4\n";
        assert_eq!(value(text, "B", "key"), Some("2"));
        assert_eq!(value(text, "B", "last"), None);
        assert_eq!(value(text, "D", "key"), None);
    }

    #[test]
    fn a_smaller_picture_keeps_its_color_up_to_the_edge() {
        let picture = RgbaImage::from_fn(64, 64, |x, _| match x < 32 {
            true => Rgba([200, 40, 40, 255]),
            false => Rgba([0, 0, 0, 0]),
        });
        let small = scaled(picture, 15);
        assert_eq!(small.dimensions(), (15, 15));
        for pixel in small.pixels().filter(|pixel| pixel.0[3] > 40) {
            assert!(pixel.0[0].abs_diff(200) < 8, "{pixel:?}");
        }
    }
}

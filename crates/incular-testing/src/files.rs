//! Pictures on disk, and what `cargo incular test` is told about them.

use incular_runtime::Screenshot;
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

/// Where a package keeps its pictures.
pub(crate) const PICTURES: &str = "tests/pictures";

/// Set by `cargo incular test --update`, or by hand to any value but `0`.
const UPDATE: &str = "INCULAR_UPDATE_PICTURES";
/// The file that `cargo incular test` reads the outcome of each check from.
const LOG: &str = "INCULAR_PICTURE_LOG";

pub(crate) fn updates_pictures() -> bool {
    std::env::var_os(UPDATE).is_some_and(|value| !value.is_empty() && value != "0")
}

/// The package under test, whose directory Cargo names to the tests it runs.
pub(crate) fn package_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

/// Where the pictures of failed checks go: `incular/pictures/<package>` in
/// the target directory, which the test's own executable is in, and the names
/// of `pictures` in it, unless those are the usual ones.
pub(crate) fn output_dir(pictures: &Path) -> PathBuf {
    let package = package_dir();
    let target = std::env::current_exe()
        .ok()
        .and_then(|executable| {
            executable
                .ancestors()
                .find(|directory| directory.join("CACHEDIR.TAG").is_file())
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| package.join("target"));
    let name = std::env::var("CARGO_PKG_NAME").unwrap_or_else(|_| "tests".into());
    let mut output = target.join("incular").join("pictures").join(name);
    if pictures != Path::new(PICTURES) {
        output.extend(pictures.components().filter_map(|part| match part {
            Component::Normal(part) => Some(part),
            _ => None,
        }));
    }
    output
}

/// `path` as a person at the top of the package would write it.
pub(crate) fn shown(path: &Path) -> String {
    path.strip_prefix(package_dir())
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The picture at `path`, or `None` when there is no such file.
pub(crate) fn read(path: &Path) -> io::Result<Option<Screenshot>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    decode(&bytes).map(Some)
}

fn decode(bytes: &[u8]) -> io::Result<Screenshot> {
    let invalid = |error: String| io::Error::new(io::ErrorKind::InvalidData, error);
    if bytes.starts_with(b"version https://git-lfs") {
        // Not the picture's fault, so `--update` must not replace it.
        return Err(io::Error::other(
            "Git LFS has not fetched it; run `git lfs pull`",
        ));
    }
    let broken = |error: png::DecodingError| invalid(error.to_string());
    let mut decoder = png::Decoder::new(io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(broken)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| invalid("the picture is too large".into()))?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(broken)?;
    pixels.truncate(frame.buffer_size());
    let rgba8 = match frame.color_type {
        png::ColorType::Rgba => pixels,
        png::ColorType::Rgb => widen(&pixels, |[red, green, blue]| [red, green, blue, 255]),
        png::ColorType::GrayscaleAlpha => widen(&pixels, |[gray, alpha]| [gray, gray, gray, alpha]),
        png::ColorType::Grayscale => widen(&pixels, |[gray]| [gray, gray, gray, 255]),
        png::ColorType::Indexed => return Err(invalid("the palette was not expanded".into())),
    };
    Screenshot::from_rgba8(frame.width, frame.height, rgba8)
        .map_err(|error| invalid(error.to_string()))
}

fn widen<const N: usize>(pixels: &[u8], pixel: impl Fn([u8; N]) -> [u8; 4]) -> Vec<u8> {
    pixels
        .as_chunks::<N>()
        .0
        .iter()
        .flat_map(|channels| pixel(*channels))
        .collect()
}

/// Writes a picture, without an alpha channel when all of it is opaque.
pub(crate) fn write(path: &Path, picture: &Screenshot) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let opaque = picture
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == 255);
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, picture.width(), picture.height());
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    encoder.set_color(if opaque {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    let mut writer = encoder.write_header()?;
    if opaque {
        let pixels: Vec<u8> = picture
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        writer.write_image_data(&pixels)?;
    } else {
        writer.write_image_data(picture.pixels())?;
    }
    writer.finish()?;
    fs::write(path, bytes)
}

/// What became of one check.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Outcome {
    Matched,
    Added,
    Updated,
    Failed,
}

/// Tells `cargo incular test`, when it runs this test, what became of a
/// picture and which file to look at. One line in one write, since tests in
/// other processes write to the same file.
pub(crate) fn report(outcome: Outcome, picture: &Path, look_at: Option<&Path>) {
    let Some(log) = std::env::var_os(LOG) else {
        return;
    };
    let outcome = match outcome {
        Outcome::Matched => "matched",
        Outcome::Added => "added",
        Outcome::Updated => "updated",
        Outcome::Failed => "failed",
    };
    let look_at = look_at.map_or_else(String::new, |path| path.display().to_string());
    let line = format!("{outcome}\t{}\t{look_at}\n", picture.display());
    let written = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .and_then(|mut file| file.write_all(line.as_bytes()));
    if let Err(error) = written {
        eprintln!("cannot write {}: {error}", Path::new(&log).display());
    }
}

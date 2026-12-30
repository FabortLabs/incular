//! Comparing an app with its saved pictures.

use crate::{
    app::{Picture, Pictured},
    compare::{Comparison, Tolerance, side_by_side},
    files::{self, Outcome},
};
use incular_core::Rect;
use std::{
    fmt::Write as _,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Checks that `subject` looks like the saved picture
/// `tests/pictures/<name>.png` of the package under test.
///
/// `cargo incular test --update` saves the pictures that are missing or no
/// longer match. Look at them before you commit them.
///
/// # Panics
/// Panics if the picture is missing or does not match. The message says
/// where they differ, and names a file that shows the expected picture, the
/// actual one and the changes side by side.
///
/// ```no_run
/// use incular_testing::assert_matches_image;
/// use incular_widgets::Text;
///
/// assert_matches_image(Text::new("Hello"), "hello");
/// ```
#[track_caller]
pub fn assert_matches_image(subject: impl Pictured, name: &str) {
    PictureCheck::new(name).check(subject);
}

/// [`assert_matches_image`] with its own tolerance or directory.
///
/// ```no_run
/// use incular_testing::{PictureCheck, Tolerance};
/// use incular_widgets::Text;
///
/// PictureCheck::new("hello")
///     .tolerance(Tolerance::EXACT)
///     .check(Text::new("Hello"));
/// ```
#[derive(Clone, Debug)]
pub struct PictureCheck {
    name: String,
    directory: PathBuf,
    tolerance: Tolerance,
}

impl PictureCheck {
    /// A check against `<name>.png`. A `/` in the name puts the picture in a
    /// directory of its own.
    ///
    /// # Panics
    /// Panics if the name is not a plain relative path.
    #[must_use]
    #[track_caller]
    pub fn new(name: &str) -> Self {
        let plain = |part: &str| {
            !part.is_empty()
                && !part.starts_with('.')
                && part.chars().all(|character| {
                    character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | ' ')
                })
        };
        assert!(
            name.split('/').all(plain),
            "a picture's name is letters, digits, `-`, `_`, `.` and `/`, not {name:?}"
        );
        Self {
            name: name.to_owned(),
            directory: PathBuf::from(files::PICTURES),
            tolerance: Tolerance::default(),
        }
    }

    /// The directory that holds the pictures, from the package's own:
    /// `tests/pictures` unless set.
    #[must_use]
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = directory.into();
        self
    }

    /// How much the pictures may differ.
    #[must_use]
    pub const fn tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// Runs the check, as [`assert_matches_image`] does.
    ///
    /// # Panics
    /// Panics if the picture is missing or does not match.
    #[track_caller]
    pub fn check(&self, subject: impl Pictured) {
        let actual = subject.picture();
        let file = format!("{}.png", self.name);
        let saved = files::package_dir().join(&self.directory).join(&file);
        let output = files::output_dir(&self.directory);
        let new = output.join(format!("{}.new.png", self.name));
        let diff = output.join(format!("{}.diff.png", self.name));
        // What an earlier run left there no longer holds.
        for path in [&new, &diff] {
            let _ = fs::remove_file(path);
        }
        let updates = files::updates_pictures();
        let expected = match files::read(&saved) {
            Ok(expected) => expected,
            // A new picture replaces a damaged one.
            Err(error) if updates && error.kind() == ErrorKind::InvalidData => {
                save(&saved, &actual);
                files::report(Outcome::Updated, &saved, None);
                return;
            }
            Err(error) => {
                save(&new, &actual);
                files::report(Outcome::Failed, &saved, Some(&new));
                panic!(
                    "cannot read {}: {error}\n  look at: {}\n  accept:  cargo incular test \
                     --update",
                    files::shown(&saved),
                    new.display()
                );
            }
        };
        let found = expected
            .as_ref()
            .map(|expected| self.tolerance.compare(expected, &actual.pixels));
        if found.as_ref().is_some_and(|found| found.matches) {
            files::report(Outcome::Matched, &saved, None);
            return;
        }
        if updates {
            save(&saved, &actual);
            let outcome = match expected {
                Some(_) => Outcome::Updated,
                None => Outcome::Added,
            };
            files::report(outcome, &saved, None);
            return;
        }
        let (Some(expected), Some(found)) = (expected, found) else {
            save(&new, &actual);
            files::report(Outcome::Failed, &saved, Some(&new));
            panic!(
                "there is no picture {}\n  look at: {}\n  accept:  cargo incular test --update",
                files::shown(&saved),
                new.display()
            );
        };
        let sheet = side_by_side(&expected, &actual.pixels, &found);
        files::write(&diff, &sheet)
            .unwrap_or_else(|error| panic!("cannot write {}: {error}", diff.display()));
        files::report(Outcome::Failed, &saved, Some(&diff));
        let what = if (expected.width(), expected.height())
            == (actual.pixels.width(), actual.pixels.height())
        {
            changes(&found, &actual)
        } else {
            format!(
                "the size was {} × {} and is {} × {} pixels",
                expected.width(),
                expected.height(),
                actual.pixels.width(),
                actual.pixels.height()
            )
        };
        panic!(
            "the app no longer matches {}\n  {what}\n  look at: {} (expected, actual, \
             changes)\n  accept:  cargo incular test --update",
            files::shown(&saved),
            diff.display()
        );
    }
}

#[track_caller]
fn save(path: &Path, picture: &Picture) {
    files::write(path, &picture.pixels)
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
}

/// Says which part of the app changed, in logical pixels and by the labels
/// of what is there.
fn changes(found: &Comparison, actual: &Picture) -> String {
    const LISTED: usize = 5;
    let pixels = actual.pixels.pixels().len() / 4;
    let mut text = format!(
        "{} of {pixels} pixels changed, by up to {:.0}%",
        found.changed_pixels,
        found.largest_difference * 100.
    );
    for area in found.areas.iter().take(LISTED) {
        let logical = |length: f32| f64::from(length) / actual.scale;
        let _ = write!(
            text,
            "\n  changed: {:.0} × {:.0} at ({:.0}, {:.0})",
            logical(area.size.width).ceil(),
            logical(area.size.height).ceil(),
            logical(area.origin.x),
            logical(area.origin.y)
        );
        if let Some(label) = label_at(actual, area) {
            let _ = write!(text, ", in {label:?}");
        }
    }
    if found.areas.len() > LISTED {
        let _ = write!(text, "\n  and {} more areas", found.areas.len() - LISTED);
    }
    text
}

/// The label of the smallest labeled widget that a changed area touches.
fn label_at<'a>(actual: &'a Picture, area: &Rect) -> Option<&'a str> {
    let scale = actual.scale as f32;
    actual
        .labels
        .iter()
        .rev()
        .find(|(bounds, _)| {
            bounds.origin.x * scale < area.origin.x + area.size.width
                && bounds.origin.y * scale < area.origin.y + area.size.height
                && (bounds.origin.x + bounds.size.width) * scale > area.origin.x
                && (bounds.origin.y + bounds.size.height) * scale > area.origin.y
        })
        .map(|(_, label)| label.as_str())
}

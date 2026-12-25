#![doc = include_str!("../README.md")]

mod filled;
mod outlined;
mod rounded;
mod sharp;

use std::{cell::RefCell, sync::Arc};

use incular_core::{Offset, Rect, Size, fast_hash::FastHashMap};
use incular_rendering::Path;
use incular_widgets::{Icon, Widget};

/// The side of the square canvas the outlines are drawn on.
const CANVAS: f32 = 512.;

/// The Material icons, named as in Flutter's `Icons`.
pub struct Icons;

/// One icon of [`Icons`]. Use it as a widget, or in [`Icon::new`] to give it
/// a size or a color of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialIcon {
    /// An SVG path of the commands `m l h v c z` and integers.
    outline: &'static str,
    mirrored: bool,
}

impl MaterialIcon {
    const fn new(outline: &'static str) -> Self {
        Self {
            outline,
            mirrored: false,
        }
    }

    const fn mirrored(outline: &'static str) -> Self {
        Self {
            outline,
            mirrored: true,
        }
    }

    /// Whether right-to-left text mirrors the icon.
    #[must_use]
    pub const fn match_text_direction(self) -> bool {
        self.mirrored
    }

    /// The outline on a square canvas 512 units wide. Every call for one
    /// icon returns the same path, so its uses share one mesh.
    #[must_use]
    pub fn path(self) -> Arc<Path> {
        thread_local! {
            static PATHS: RefCell<FastHashMap<usize, Arc<Path>>> = RefCell::default();
        }
        PATHS.with_borrow_mut(|paths| {
            paths
                .entry(self.outline.as_ptr() as usize)
                .or_insert_with(|| Arc::new(read(self.outline)))
                .clone()
        })
    }
}

impl From<MaterialIcon> for Icon {
    fn from(icon: MaterialIcon) -> Self {
        Self::new(icon.path())
            .view_box(Rect::from_origin_size(
                Offset::ZERO,
                Size::new(CANVAS, CANVAS),
            ))
            .match_text_direction(icon.mirrored)
    }
}

impl From<MaterialIcon> for Widget {
    fn from(icon: MaterialIcon) -> Self {
        Icon::from(icon).into()
    }
}

/// Reads an outline `scripts/material-icons.py` wrote.
fn read(outline: &str) -> Path {
    let mut path = Path::builder();
    let mut rest = outline.as_bytes();
    let mut command = b'm';
    let mut at = Offset::ZERO;
    let mut start = Offset::ZERO;
    while let Some(&byte) = rest.first() {
        if byte.is_ascii_alphabetic() {
            command = byte;
            rest = &rest[1..];
            if command == b'z' {
                path.close();
                at = start;
            }
            continue;
        }
        let mut next = || number(&mut rest);
        match command {
            b'm' => {
                at = at + Offset::new(next(), next());
                start = at;
                path.move_to(at);
            }
            b'c' => {
                let a = at + Offset::new(next(), next());
                let b = at + Offset::new(next(), next());
                at = at + Offset::new(next(), next());
                path.cubic_to(a, b, at);
            }
            _ => {
                at = at
                    + match command {
                        b'h' => Offset::new(next(), 0.),
                        b'v' => Offset::new(0., next()),
                        _ => Offset::new(next(), next()),
                    };
                path.line_to(at);
            }
        }
    }
    path.build()
}

/// Takes one integer and the space before it off the front of `text`.
fn number(text: &mut &[u8]) -> f32 {
    if let [b' ', rest @ ..] = text {
        *text = rest;
    }
    let negative = if let [b'-', rest @ ..] = text {
        *text = rest;
        true
    } else {
        false
    };
    let mut value = 0_i32;
    while let [digit @ b'0'..=b'9', rest @ ..] = text {
        value = value * 10 + i32::from(digit - b'0');
        *text = rest;
    }
    (if negative { -value } else { value }) as f32
}

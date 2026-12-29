//! Outline icons on a 24 x 24 grid, written as SVG path data.
//!
//! `Icon` draws any [`Path`], so an app can bring its own icon set without an
//! icon font. [`icon`] parses the data once per thread and shares the path.

#![allow(dead_code)]

use incular::prelude::*;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

pub const ALERT: &str = "M12 4 L21 19.5 H3 Z M12 10 V14 M12 16.7 V16.8";
pub const ARCHIVE: &str = "M3.5 5 H20.5 V9 H3.5 Z M5 9 V19 H19 V9 M10 13 H14";
pub const ARROW_LEFT: &str = "M19 12 H5 M11 6 L5 12 L11 18";
pub const ARROW_RIGHT: &str = "M5 12 H19 M13 6 L19 12 L13 18";
pub const BELL: &str =
    "M6 16 V10.5 A6 6 0 0 1 18 10.5 V16 L19.5 18 H4.5 Z M10 20.5 A2.2 2.2 0 0 0 14 20.5";
pub const BLOCKS: &str = "M4 8 H10 V14 H16 V20 H4 Z M4 14 H10 V20 M14 4 H20 V10 H14 Z";
pub const BOLT: &str = "M13 3 L5 13.5 H11.5 L11 21 L19 10.5 H12.5 Z";
pub const BOOKMARK: &str = "M7 4 H17 V20 L12 16 L7 20 Z";
pub const BRACES: &str = "M9 4 C6 4 7 7 7 9 C7 11 6 12 4.5 12 C6 12 7 13 7 15 C7 17 6 20 9 20 \
    M15 4 C18 4 17 7 17 9 C17 11 18 12 19.5 12 C18 12 17 13 17 15 C17 17 18 20 15 20";
pub const BUG: &str = "M8 9 H16 V14 A4 5 0 0 1 8 14 Z M9.5 9 A2.5 2.5 0 0 1 14.5 9 \
    M8 12.5 H4 M16 12.5 H20 M8.5 16 L5 18.5 M15.5 16 L19 18.5 M8 9.5 L5.5 7 M16 9.5 L18.5 7";
pub const CALENDAR: &str = "M4 6 H20 V20 H4 Z M4 10.5 H20 M8.5 3.5 V7.5 M15.5 3.5 V7.5";
pub const CHART: &str = "M5 20 V12 M12 20 V4.5 M19 20 V9";
pub const CHECK: &str = "M5 12.5 L10 17.5 L19 7";
pub const CHEVRON_DOWN: &str = "M6.5 9.5 L12 15 L17.5 9.5";
pub const CHEVRON_RIGHT: &str = "M9.5 6.5 L15 12 L9.5 17.5";
pub const CHEVRON_LEFT: &str = "M14.5 6.5 L9 12 L14.5 17.5";
pub const CIRCLE: &str = "M20 12 A8 8 0 1 1 4 12 A8 8 0 1 1 20 12 Z";
pub const CIRCLE_CHECK: &str =
    "M20.5 12 A8.5 8.5 0 1 1 3.5 12 A8.5 8.5 0 1 1 20.5 12 Z M8 12.3 L11 15.2 L16.2 9.3";
pub const CIRCLE_X: &str =
    "M20.5 12 A8.5 8.5 0 1 1 3.5 12 A8.5 8.5 0 1 1 20.5 12 Z M9 9 L15 15 M15 9 L9 15";
pub const CLOCK: &str =
    "M20.5 12 A8.5 8.5 0 1 1 3.5 12 A8.5 8.5 0 1 1 20.5 12 Z M12 7 V12 L15.5 14";
pub const CLOSE: &str = "M6.5 6.5 L17.5 17.5 M17.5 6.5 L6.5 17.5";
pub const CODE: &str = "M8.5 7 L3.5 12 L8.5 17 M15.5 7 L20.5 12 L15.5 17";
pub const COPY: &str = "M9 9 H20 V20 H9 Z M5.5 15 H4 V4 H15 V5.5";
pub const DOWNLOAD: &str = "M12 4 V15 M7 10.5 L12 15.5 L17 10.5 M4.5 19.5 H19.5";
pub const EDIT: &str = "M4 20 L5 15.5 L16.5 4 L20 7.5 L8.5 19 Z M14 6.5 L17.5 10";
pub const EYE: &str = "M2.5 12 C5 7.5 8.5 5.5 12 5.5 C15.5 5.5 19 7.5 21.5 12 \
    C19 16.5 15.5 18.5 12 18.5 C8.5 18.5 5 16.5 2.5 12 Z M15 12 A3 3 0 1 1 9 12 A3 3 0 1 1 15 12 Z";
pub const FILE: &str = "M6 3.5 H14 L18.5 8 V20.5 H6 Z M13.5 3.5 V8.5 H18.5";
pub const FILES: &str =
    "M8.5 3.5 H15.5 L19.5 7.5 V16.5 H8.5 Z M15 3.5 V8 H19.5 M8.5 7.5 H4.5 V20.5 H15.5 V16.5";
pub const FOLDER: &str = "M3.5 5.5 H9.5 L11.5 8 H20.5 V19 H3.5 Z";
pub const FOLDER_OPEN: &str =
    "M3.5 18.5 V5.5 H9.5 L11.5 8 H18.5 V11 M3.5 18.5 L6.5 11 H21.5 L18.5 18.5 Z";
pub const GIT_BRANCH: &str = "M7 8.5 V15.5 M9.5 6 A2.5 2.5 0 1 1 4.5 6 A2.5 2.5 0 1 1 9.5 6 Z \
    M9.5 18 A2.5 2.5 0 1 1 4.5 18 A2.5 2.5 0 1 1 9.5 18 Z \
    M19.5 8 A2.5 2.5 0 1 1 14.5 8 A2.5 2.5 0 1 1 19.5 8 Z M17 10.5 C17 14 13 13.5 9 15.5";
pub const GLOBE: &str = "M20.5 12 A8.5 8.5 0 1 1 3.5 12 A8.5 8.5 0 1 1 20.5 12 Z M3.5 12 H20.5 \
    M12 3.5 C16.5 8.5 16.5 15.5 12 20.5 C7.5 15.5 7.5 8.5 12 3.5 Z";
pub const GRID: &str = "M4 4 H10.5 V10.5 H4 Z M13.5 4 H20 V10.5 H13.5 Z M4 13.5 H10.5 V20 H4 Z \
    M13.5 13.5 H20 V20 H13.5 Z";
pub const HEART: &str = "M12 20 C5 15 3.5 12 3.5 9 A4.3 4.3 0 0 1 12 7.5 A4.3 4.3 0 0 1 20.5 9 \
    C20.5 12 19 15 12 20 Z";
pub const HOME: &str = "M4 11 L12 4 L20 11 V20 H14.5 V14.5 H9.5 V20 H4 Z";
pub const IMAGE: &str = "M3.5 5 H20.5 V19 H3.5 Z M3.5 16 L9 11 L15.5 19 M13 15.5 L16 13 L20.5 17 \
    M17 9 A1.4 1.4 0 1 1 14.2 9 A1.4 1.4 0 1 1 17 9 Z";
pub const INBOX: &str =
    "M3.5 13.5 L6.5 5 H17.5 L20.5 13.5 V19 H3.5 Z M3.5 13.5 H8.5 L10 16 H14 L15.5 13.5 H20.5";
pub const INFO: &str =
    "M20.5 12 A8.5 8.5 0 1 1 3.5 12 A8.5 8.5 0 1 1 20.5 12 Z M12 11 V16.5 M12 7.7 V7.8";
pub const LAYERS: &str =
    "M12 4 L21 9 L12 14 L3 9 Z M4.5 13 L12 17 L19.5 13 M4.5 16.5 L12 20.5 L19.5 16.5";
pub const LIST: &str =
    "M8.5 6.5 H20 M8.5 12 H20 M8.5 17.5 H20 M4.5 6.5 V6.6 M4.5 12 V12.1 M4.5 17.5 V17.6";
pub const LOCK: &str = "M5.5 11 H18.5 V20 H5.5 Z M8.5 11 V8 A3.5 3.5 0 0 1 15.5 8 V11";
pub const MAIL: &str = "M3.5 5.5 H20.5 V18.5 H3.5 Z M3.5 7 L12 13 L20.5 7";
pub const MENU: &str = "M4 7 H20 M4 12 H20 M4 17 H20";
pub const MESSAGE: &str = "M4 5 H20 V16.5 H11 L7 20 V16.5 H4 Z";
pub const MINUS: &str = "M5 12 H19";
pub const MOON: &str = "M19.5 14 A8 8 0 1 1 10 4.5 A6.5 6.5 0 0 0 19.5 14 Z";
pub const MORE: &str = "M5 11.6 V12.4 M12 11.6 V12.4 M19 11.6 V12.4";
pub const MOVE: &str = "M12 3.5 V20.5 M3.5 12 H20.5 M9.5 6 L12 3.5 L14.5 6 M9.5 18 L12 20.5 L14.5 18 \
    M6 9.5 L3.5 12 L6 14.5 M18 9.5 L20.5 12 L18 14.5";
pub const PALETTE: &str = "M12 3.5 A8.5 8.5 0 1 0 12 20.5 C14.5 20.5 13 17.5 14 16.5 C15.5 15 20.5 17 20.5 12 \
    C20.5 7 16.5 3.5 12 3.5 Z M8 10.5 V10.6 M12 7.5 V7.6 M16 10.5 V10.6 M8 14.5 V14.6";
pub const PANEL_BOTTOM: &str = "M3.5 4.5 H20.5 V19.5 H3.5 Z M3.5 14.5 H20.5";
pub const PANEL_LEFT: &str = "M3.5 4.5 H20.5 V19.5 H3.5 Z M9 4.5 V19.5";
pub const PANEL_RIGHT: &str = "M3.5 4.5 H20.5 V19.5 H3.5 Z M15 4.5 V19.5";
pub const PAUSE: &str = "M8.5 5.5 V18.5 M15.5 5.5 V18.5";
pub const PLAY: &str = "M7.5 5 L19 12 L7.5 19 Z";
pub const PLUS: &str = "M12 5 V19 M5 12 H19";
pub const REFRESH: &str = "M19.5 12 A7.5 7.5 0 1 1 17 6.5 L19.5 9 M19.5 4 V9 H14.5";
pub const ROCKET: &str = "M9 15 C9 9 12 4.5 19.5 4.5 C19.5 12 15 15 9 15 Z M9 15 L5.5 18.5 \
    M10.5 9 H6.5 L4.5 12.5 H9 M15 13.5 V17.5 L11.5 19.5 V15";
pub const SEARCH: &str =
    "M17.5 11 A6.5 6.5 0 1 1 4.5 11 A6.5 6.5 0 1 1 17.5 11 Z M16 16 L20.5 20.5";
pub const SEND: &str = "M20.5 3.5 L3.5 10.5 L11 13 L13.5 20.5 Z M20.5 3.5 L11 13";
pub const SETTINGS: &str = "M4 7 H12.5 M17.5 7 H20 M4 17 H6.5 M11.5 17 H20 \
    M17.5 7 A2.5 2.5 0 1 1 12.5 7 A2.5 2.5 0 1 1 17.5 7 Z \
    M11.5 17 A2.5 2.5 0 1 1 6.5 17 A2.5 2.5 0 1 1 11.5 17 Z";
pub const SHARE: &str = "M12 15 V4 M7.5 8 L12 3.5 L16.5 8 M5 12 V20 H19 V12";
pub const SLIDERS: &str = "M4 8 H11 M15 8 H20 M4 16 H7 M11 16 H20 \
    M13 6 A2 2 0 1 0 13 10 A2 2 0 1 0 13 6 Z M9 14 A2 2 0 1 0 9 18 A2 2 0 1 0 9 14 Z";
pub const SPARKLE: &str = "M12 4 L13.8 10.2 L20 12 L13.8 13.8 L12 20 L10.2 13.8 L4 12 L10.2 10.2 Z";
pub const STAR: &str = "M12 3.5 L14.6 9 L20.5 9.8 L16.2 13.9 L17.3 19.8 L12 16.9 L6.7 19.8 L7.8 13.9 \
    L3.5 9.8 L9.4 9 Z";
pub const SUN: &str = "M16 12 A4 4 0 1 1 8 12 A4 4 0 1 1 16 12 Z M12 3 V5 M12 19 V21 M3 12 H5 M19 12 H21 \
    M5.6 5.6 L7 7 M17 17 L18.4 18.4 M18.4 5.6 L17 7 M7 17 L5.6 18.4";
pub const TAG: &str = "M4 4 H11.5 L20.5 13 L13 20.5 L4 11.5 Z M8.3 8.3 V8.4";
pub const TERMINAL: &str = "M3.5 4.5 H20.5 V19.5 H3.5 Z M7 9 L10 12 L7 15 M12.5 15 H16.5";
pub const TRASH: &str =
    "M4 6.5 H20 M9 6.5 V4 H15 V6.5 M6 6.5 L7 20 H17 L18 6.5 M10 10.5 V16 M14 10.5 V16";
pub const USER: &str = "M16 8 A4 4 0 1 1 8 8 A4 4 0 1 1 16 8 Z M4.5 20 A7.5 6 0 0 1 19.5 20";
pub const USERS: &str = "M12.5 8 A3.5 3.5 0 1 1 5.5 8 A3.5 3.5 0 1 1 12.5 8 Z M2.5 19 A6.5 5.5 0 0 1 15.5 19 \
    M15 4.8 A3.5 3.5 0 0 1 15 11.2 M17.5 13.8 A6 5.5 0 0 1 21.5 19";

/// The icon drawn from `data`, one of the constants above, as an outline.
pub fn icon(data: &'static str, size: f32, color: Color) -> Widget {
    themed(data).size(size).brush(color).into()
}

/// An [`icon`] that takes its color and size from the nearest `IconTheme`,
/// such as the one of the button around it.
pub fn themed(data: &'static str) -> Icon {
    Icon::new(path(data))
        .view_box(Rect::from_origin_size(Offset::ZERO, Size::new(24.0, 24.0)))
        .stroke(Stroke {
            width: 1.75,
            cap: LineCap::Round,
            join: LineJoin::Round,
            ..Stroke::default()
        })
}

thread_local! {
    static PATHS: RefCell<HashMap<&'static str, Arc<Path>>> = RefCell::default();
}

fn path(data: &'static str) -> Arc<Path> {
    PATHS.with_borrow_mut(|paths| {
        paths
            .entry(data)
            .or_insert_with(|| Arc::new(parse(data)))
            .clone()
    })
}

/// Parses the absolute SVG path commands the icons use: `M L H V C A Z`,
/// each with its letter and with spaces between the numbers.
fn parse(data: &str) -> Path {
    let mut path = PathBuilder::default();
    let mut tokens = data.split_ascii_whitespace().peekable();
    let mut at = Offset::ZERO;
    while let Some(token) = tokens.next() {
        let (command, first) = token.split_at(1);
        let rest = std::iter::from_fn(|| tokens.next_if(|t| !t.starts_with(char::is_alphabetic)));
        let mut numbers = std::iter::once(first)
            .chain(rest)
            .map(|number| number.parse::<f32>().expect("icon coordinate"));
        let mut next = || numbers.next().expect("complete icon command");
        match command {
            "M" => {
                at = Offset::new(next(), next());
                path.move_to(at);
            }
            "L" => {
                at = Offset::new(next(), next());
                path.line_to(at);
            }
            "H" => {
                at.x = next();
                path.line_to(at);
            }
            "V" => {
                at.y = next();
                path.line_to(at);
            }
            "C" => {
                let first = Offset::new(next(), next());
                let second = Offset::new(next(), next());
                at = Offset::new(next(), next());
                path.cubic_to(first, second, at);
            }
            "A" => {
                let options = ArcToPointOptions {
                    radius: Offset::new(next(), next()),
                    rotation_degrees: next(),
                    large_arc: next() != 0.0,
                    clockwise: next() != 0.0,
                };
                at = Offset::new(next(), next());
                path.arc_to_point(at, options);
            }
            "Z" => {
                path.close();
            }
            other => panic!("unsupported icon command {other:?}"),
        }
    }
    path.build()
}

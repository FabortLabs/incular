//! The generated outlines, and how an icon paints them.

use std::sync::Arc;

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_material_icons::{Icons, MaterialIcon};
use incular_rendering::PaintCommand;
use incular_widgets::{Center, Directionality, Icon, Widget, internal::WidgetTree};

/// Where `icon` paints in a 100 px square.
fn painted(direction: TextDirection, icon: impl Into<Widget>) -> Rect {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(direction, Center::new(icon)).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let mut origin = Offset::ZERO;
    let mut saved = Vec::new();
    for command in tree.paint().expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                saved.push(origin);
                origin = transform.transform_point(origin);
            }
            PaintCommand::PopTransform => origin = saved.pop().expect("balanced"),
            PaintCommand::FillPath { path, .. } => {
                let bounds = path.bounds().expect("an outline");
                return Rect::from_origin_size(bounds.origin + origin, bounds.size);
            }
            _ => {}
        }
    }
    panic!("the icon painted no path");
}

fn near(rect: Rect, left: f32, top: f32, width: f32, height: f32) -> bool {
    [
        rect.origin.x - left,
        rect.origin.y - top,
        rect.size.width - width,
        rect.size.height - height,
    ]
    .iter()
    .all(|difference| difference.abs() < 0.1)
}

#[test]
fn an_icon_fills_its_place_on_the_24_px_grid() {
    // Material's `add` spans 5..19 of 24.
    let add = painted(TextDirection::Ltr, Icons::ADD);
    assert!(near(add, 43., 43., 14., 14.), "{add:?}");
    let large = painted(TextDirection::Ltr, Icon::new(Icons::ADD).size(48.));
    assert!(near(large, 36., 36., 28., 28.), "{large:?}");
}

#[test]
fn right_to_left_text_mirrors_only_icons_that_point_along_it() {
    // `chevron_right` spans 8.59..16 of 24.
    let ltr = painted(TextDirection::Ltr, Icons::CHEVRON_RIGHT);
    let rtl = painted(TextDirection::Rtl, Icons::CHEVRON_RIGHT);
    assert!(near(ltr, 46.59, 44., 7.41, 12.), "{ltr:?}");
    assert!(near(rtl, 46., 44., 7.41, 12.), "{rtl:?}");
    assert!(!Icons::CHECK.match_text_direction());
    assert_eq!(
        painted(TextDirection::Ltr, Icons::CHECK),
        painted(TextDirection::Rtl, Icons::CHECK),
    );
}

#[test]
fn uses_of_one_icon_share_its_path() {
    assert!(Arc::ptr_eq(&Icons::HOME.path(), &Icons::HOME.path()));
}

#[test]
fn every_command_of_an_outline_is_read() {
    // Curves, holes and every style; the bounds are the font's, with
    // control points.
    let cases: [(MaterialIcon, [f32; 4]); 5] = [
        (Icons::SETTINGS, [56.0, 51.0, 456.0, 461.0]),
        (Icons::SETTINGS_OUTLINED, [47.0, 43.0, 465.0, 469.0]),
        (Icons::FAVORITE_ROUNDED, [40.0, 47.0, 472.0, 444.0]),
        (Icons::PALETTE_SHARP, [43.0, 43.0, 469.0, 469.0]),
        (Icons::FINGERPRINT, [63.0, 43.0, 449.0, 469.0]),
    ];
    for (icon, [left, top, right, bottom]) in cases {
        let bounds = icon.path().bounds().expect("an outline");
        let found = [
            bounds.origin.x,
            bounds.origin.y,
            bounds.origin.x + bounds.size.width,
            bounds.origin.y + bounds.size.height,
        ];
        for (found, expected) in found.iter().zip([left, top, right, bottom]) {
            assert!((found - expected).abs() < 0.5, "{icon:?}: {found}");
        }
    }
}

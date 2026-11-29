#![cfg(debug_assertions)]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, DisplayList, FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{ColoredBox, Padding, SizedBox, Widget};

const BOUNDS_INK: Color = Color::rgba(0, 255, 255, 255);
const SPACING_INK: Color = Color::rgba(0x90, 0x90, 0x90, 0x90);
const FILL_INK: Color = Color::rgba(0, 0x90, 0xff, 0x90);
const OUTLINE_INK: Color = Color::rgba(0, 0x90, 0xff, 0xff);

fn overlay_colors(list: &DisplayList) -> Vec<Color> {
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokePath {
                brush: Brush::Solid(color),
                ..
            }
            | PaintCommand::FillPath {
                brush: Brush::Solid(color),
                ..
            }
            | PaintCommand::Rect { color, .. }
                if [BOUNDS_INK, SPACING_INK, FILL_INK, OUTLINE_INK].contains(color) =>
            {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn mounted_padding_debug_paint_distinguishes_an_empty_box_from_an_occupied_one() {
    let padding = EdgeInsets::from_ltrb(10., 12., 20., 13.);
    let mut runtime = Runtime::new(Padding::empty(padding).into()).unwrap();
    let outer_constraints = Constraints::at_most(100., 100.);
    let (normal, _) = runtime.run_frame(outer_constraints).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    let root = runtime.tree().root().unwrap();
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(30., 25.))
    );
    let layouts = runtime.tree().diagnostics().layouts;

    runtime.set_debug_paint_padding(true);
    assert!(runtime.frame_requested());
    let (empty, _) = runtime.run_frame(outer_constraints).unwrap();
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);
    assert_eq!(overlay_colors(&empty), [BOUNDS_INK, SPACING_INK]);
    assert!(empty.commands().iter().any(|command| matches!(command,
        PaintCommand::Rect { rect, color } if *color == SPACING_INK
            && *rect == Rect::from_origin_size(Offset::ZERO, Size::new(30., 25.))
    )));
    assert!(!runtime.frame_requested());
    runtime.set_debug_paint_padding(true);
    assert!(!runtime.frame_requested());

    let child = ColoredBox::new(Color::BLACK, SizedBox::from_size(Size::new(30., 22.)));
    let child = Widget::from(child).with_key("child");
    runtime
        .schedule_update(root, Padding::empty(padding).child(child).into())
        .unwrap();
    let (occupied, _) = runtime.run_frame(outer_constraints).unwrap();
    assert_eq!(runtime.tree().root(), Some(root));
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(60., 47.))
    );
    let child = runtime.tree().element_with_key(&"child".into()).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(child),
        Some(Rect::from_origin_size(
            Offset::new(10., 12.),
            Size::new(30., 22.)
        ))
    );
    assert_eq!(
        overlay_colors(&occupied),
        [BOUNDS_INK, FILL_INK, OUTLINE_INK]
    );
    for command in occupied.commands() {
        if let PaintCommand::FillPath {
            path,
            brush: Brush::Solid(color),
            fill_rule,
        } = command
            && [FILL_INK, OUTLINE_INK].contains(color)
        {
            assert_eq!(*fill_rule, FillRule::EvenOdd);
            assert!(!path.contains(Offset::new(25., 23.), *fill_rule));
            assert!(path.contains(Offset::new(9., 23.), *fill_rule));
        }
    }

    runtime.set_debug_paint_padding(false);
    let (disabled, _) = runtime.run_frame(outer_constraints).unwrap();
    assert!(overlay_colors(&disabled).is_empty());
    assert!(disabled.commands().iter().any(|command| matches!(command,
        PaintCommand::Rect { color, .. } if *color == Color::BLACK
    )));

    runtime
        .schedule_update(root, Padding::builder().padding(padding).build().into())
        .unwrap();
    runtime.run_frame(outer_constraints).unwrap();
    assert!(!runtime.tree().element_exists(child));
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(30., 25.))
    );
}

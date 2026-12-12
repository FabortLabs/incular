//! Flutter render debug baselines are opt-in and do not affect layout.
#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Rect, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{Text, Widget};

const IDEOGRAPHIC: Color = Color::from_argb32(0xffff_d000);
const ALPHABETIC: Color = Color::from_argb32(0xff00_ff00);

fn lines(list: &DisplayList) -> Vec<(Color, f32, Rect)> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokePath {
                path,
                brush: Brush::Solid(color),
                stroke,
            } if (*color == IDEOGRAPHIC || *color == ALPHABETIC) => {
                Some((*color, stroke.width, path.bounds().unwrap()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn enabling_baseline_guides_paints_both_measured_lines_once_without_layout() {
    let size = Size::new(160., 90.);
    let bounds = Constraints::tight(size);
    let mut first = Runtime::new(
        Text::new("Baseline probe")
            .text_direction(TextDirection::Ltr)
            .into(),
    )
    .unwrap();
    let mut second = Runtime::new(
        Text::new("Baseline probe")
            .text_direction(TextDirection::Ltr)
            .into(),
    )
    .unwrap();
    assert!(!first.debug_paint_baselines_enabled());
    assert!(lines(&first.run_frame(bounds).unwrap().0).is_empty());
    assert!(lines(&second.run_frame(bounds).unwrap().0).is_empty());
    assert!(!first.frame_requested());
    let root = first.tree().root().unwrap();
    let render = first.tree().render_id(root).unwrap();
    let baseline = first.tree().baseline(render).unwrap();

    first.set_debug_paint_baselines(true);
    assert!(first.debug_paint_baselines_enabled());
    assert!(first.frame_requested());
    let (paint, stats) = first.run_frame(bounds).unwrap();
    assert_eq!(stats.laid_out_render_objects, 0);
    let found = lines(&paint);
    assert_eq!(found.len(), 2);
    for (actual, want) in found.into_iter().zip([IDEOGRAPHIC, ALPHABETIC]) {
        let (color, width, rect) = actual;
        assert_eq!(color, want);
        assert_eq!(width, 0.25);
        assert_eq!((rect.origin.x, rect.origin.y), (0., baseline));
        assert_eq!(rect.size, Size::new(160., 0.));
    }
    assert!(!first.frame_requested());
    assert!(lines(&second.run_frame(bounds).unwrap().0).is_empty());
    assert!(!second.debug_paint_baselines_enabled());

    first.set_debug_paint_baselines(true);
    assert!(!first.frame_requested());
    first.set_debug_paint_baselines(false);
    assert!(first.frame_requested());
    let (paint, stats) = first.run_frame(bounds).unwrap();
    assert_eq!(stats.laid_out_render_objects, 0);
    assert!(lines(&paint).is_empty());
    assert!(!first.frame_requested());
    assert_eq!(first.tree().baseline(render), Some(baseline));
}

#[test]
fn a_box_without_a_real_baseline_never_draws_a_bottom_border() {
    let size = Size::new(120., 80.);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    let bounds = Constraints::tight(size);
    runtime.run_frame(bounds).unwrap();
    runtime.set_debug_paint_baselines(true);
    let (paint, stats) = runtime.run_frame(bounds).unwrap();
    assert_eq!(stats.laid_out_render_objects, 0);
    assert!(lines(&paint).is_empty());
    assert!(!runtime.frame_requested());
}

#[test]
fn debug_size_has_one_inset_outline_and_clear_default() {
    let size = Size::new(120., 80.);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    let bounds = Constraints::tight(size);
    let cyan = Color::from_argb32(0xff00_ffff);
    let outlines = |list: DisplayList| -> Vec<(f32, Rect)> {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::StrokePath {
                    path,
                    brush: Brush::Solid(color),
                    stroke,
                } if *color == cyan => Some((stroke.width, path.bounds().unwrap())),
                _ => None,
            })
            .collect()
    };
    assert!(!runtime.debug_paint_size_enabled());
    assert!(outlines(runtime.run_frame(bounds).unwrap().0).is_empty());
    assert!(!runtime.frame_requested());
    runtime.set_debug_paint_size(true);
    assert!(runtime.debug_paint_size_enabled() && runtime.frame_requested());
    let (paint, stats) = runtime.run_frame(bounds).unwrap();
    assert_eq!(stats.laid_out_render_objects, 0);
    let found = outlines(paint);
    assert_eq!(found.len(), 1);
    let (width, outline) = found[0];
    assert_eq!(width, 1.);
    assert_eq!((outline.origin.x, outline.origin.y), (0.5, 0.5));
    assert_eq!(outline.size, Size::new(119., 79.));
    assert!(!runtime.frame_requested());
    runtime.set_debug_paint_size(false);
    assert!(runtime.frame_requested());
    assert!(outlines(runtime.run_frame(bounds).unwrap().0).is_empty());
    assert!(!runtime.frame_requested());
}

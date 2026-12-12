//! A retained clip's debug bypass changes only debug scene publication.
#![cfg(debug_assertions)]

use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{ClipRect, Widget};

fn has_clip(list: &DisplayList) -> bool {
    list.commands()
        .iter()
        .any(|command| matches!(command, PaintCommand::PushClip { .. }))
}

#[test]
fn clip_bypass_leaves_child_layout_pictures_and_input_unchanged() {
    let size = Size::new(100., 60.);
    let scene = || Widget::from(ClipRect::new(Widget::box_(size, Color::WHITE)));
    let constraints = Constraints::tight(size);
    let mut first = Runtime::new(scene()).unwrap();
    let mut other = Runtime::new(scene()).unwrap();
    let point = Offset::new(26., 23.);
    assert!(has_clip(&first.run_frame(constraints).unwrap().0));
    assert!(has_clip(&other.run_frame(constraints).unwrap().0));
    let hit = first.tree().hit_test(point);
    assert!(hit.is_some());
    assert!(!first.debug_disable_clip_layers() && !first.frame_requested());

    first.set_debug_disable_clip_layers(true);
    assert!(first.debug_disable_clip_layers() && first.frame_requested());
    let (paint, stats) = first.run_frame(constraints).unwrap();
    assert!(!has_clip(&paint));
    assert_eq!(
        (
            stats.laid_out_render_objects,
            stats.repainted_render_objects
        ),
        (0, 0)
    );
    assert_eq!(first.tree().hit_test(point), hit);
    assert!(has_clip(&other.run_frame(constraints).unwrap().0));
    assert!(!other.debug_disable_clip_layers());

    first.set_debug_disable_clip_layers(true);
    assert!(!first.frame_requested());
    first.set_debug_disable_clip_layers(false);
    assert!(has_clip(&first.run_frame(constraints).unwrap().0));
    assert_eq!(first.tree().hit_test(point), hit);
}

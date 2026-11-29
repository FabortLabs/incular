#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    ColoredBox, Directionality, Opacity, Positioned, RepaintBoundary, SizedBox, Stack,
};

fn opacity(list: &DisplayList) -> Vec<f32> {
    list.commands()
        .iter()
        .filter_map(|paint| match paint {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect()
}

#[test]
fn disabling_opacity_only_changes_alpha_and_schedules_one_frame() {
    let box_ = ColoredBox::new(Color::rgba(255, 0, 0, 255), SizedBox::square(100.));
    let child = Positioned::new(Opacity::new(0.5, box_)).top(40.).left(140.);
    let root = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, Stack::new([child])));
    let mut runtime = Runtime::new(root.into()).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let (regular, _) = runtime.run_frame(constraints).unwrap();
    let root = runtime.tree().root().unwrap();
    let layer = runtime.tree().render_compositing_layer(root).unwrap();
    let expected = Rect::from_origin_size(Offset::new(140., 40.), Size::new(100., 100.));
    let position = |runtime: &Runtime| {
        runtime
            .tree()
            .compositor_layers()
            .flattened_pictures()
            .iter()
            .find(|picture| picture.local_bounds.size == Size::new(100., 100.))
            .unwrap()
            .world_bounds
    };
    assert_eq!(position(&runtime), expected);
    assert!(!runtime.frame_requested());
    assert!(!runtime.debug_disable_opacity_layers());
    assert_eq!(opacity(&regular), [128. / 255.]);

    runtime.set_debug_disable_opacity_layers(true);
    assert!(runtime.debug_disable_opacity_layers() && runtime.frame_requested());
    let (bypassed, _) = runtime.run_frame(constraints).unwrap();
    assert!(!runtime.frame_requested());
    assert!(opacity(&bypassed).is_empty());
    assert_eq!(position(&runtime), expected);
    assert_eq!(runtime.tree().render_compositing_layer(root), Some(layer));
    assert!(bypassed.commands().iter().any(|paint| matches!(paint,
        PaintCommand::Rect { color, .. } if *color == Color::rgba(255, 0, 0, 255)
    )));

    runtime.set_debug_disable_opacity_layers(true);
    assert!(!runtime.frame_requested());
    runtime.set_debug_disable_opacity_layers(false);
    assert!(runtime.frame_requested());
    let (restored, _) = runtime.run_frame(constraints).unwrap();
    assert!(!runtime.frame_requested());
    assert_eq!(opacity(&restored), [128. / 255.]);
    assert_eq!(position(&runtime), expected);
}

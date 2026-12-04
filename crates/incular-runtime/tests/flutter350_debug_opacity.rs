#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    ColoredBox, Directionality, Opacity, Positioned, RepaintBoundary, SizedBox, Stack, Widget,
};

fn opacity(list: &DisplayList) -> Vec<f32> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|paint| match paint {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect()
}

#[test]
fn disabling_opacity_before_first_frame_keeps_its_nested_boundary_at_the_paint_offset() {
    let scene = || {
        let boundary = RepaintBoundary::new(ColoredBox::new(Color::BLACK, SizedBox::square(20.)));
        let boundary = Widget::from(boundary).with_key("black boundary");
        let shifted = Positioned::new(Opacity::new(0.5, boundary))
            .top(40.)
            .left(40.);
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Stack::new([shifted]),
        ))
    };
    let mut runtime = Runtime::new(scene()).unwrap();
    let mut other = Runtime::new(scene()).unwrap();
    let constraints = Constraints::tight(Size::new(500., 500.));
    runtime.set_debug_disable_opacity_layers(true);

    let (bypassed, _) = runtime.run_frame(constraints).unwrap();
    let (untouched, _) = other.run_frame(constraints).unwrap();
    assert!(opacity(&bypassed).is_empty());
    assert_eq!(opacity(&untouched), [128. / 255.]);
    assert!(!other.debug_disable_opacity_layers());
    assert!(bypassed.expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { color, .. } if *color == Color::BLACK)
    }));
    let bounds_of_black_picture = |runtime: &Runtime| {
        runtime
            .tree()
            .compositor_layers()
            .flattened_pictures()
            .iter()
            .find(|picture| picture.local_bounds.size == Size::new(20., 20.))
            .unwrap()
            .world_bounds
    };
    let expected = Rect::from_origin_size(Offset::new(40., 40.), Size::new(20., 20.));
    assert_eq!(bounds_of_black_picture(&runtime), expected);
    assert_eq!(bounds_of_black_picture(&other), expected);
    let child = runtime
        .tree()
        .element_with_key(&"black boundary".into())
        .unwrap();
    let layer = runtime.tree().render_compositing_layer(child).unwrap();

    runtime.set_debug_disable_opacity_layers(false);
    let (restored, _) = runtime.run_frame(constraints).unwrap();
    assert_eq!(opacity(&restored), [128. / 255.]);
    assert_eq!(bounds_of_black_picture(&runtime), expected);
    assert_eq!(runtime.tree().render_compositing_layer(child), Some(layer));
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
    assert!(
        bypassed
            .expanded()
            .commands()
            .iter()
            .any(|paint| matches!(paint,
                PaintCommand::Rect { color, .. } if *color == Color::rgba(255, 0, 0, 255)
            ))
    );

    runtime.set_debug_disable_opacity_layers(true);
    assert!(!runtime.frame_requested());
    runtime.set_debug_disable_opacity_layers(false);
    assert!(runtime.frame_requested());
    let (restored, _) = runtime.run_frame(constraints).unwrap();
    assert!(!runtime.frame_requested());
    assert_eq!(opacity(&restored), [128. / 255.]);
    assert_eq!(position(&runtime), expected);
}

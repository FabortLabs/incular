//! Retained baseline caching through the core-only test fixtures in baseline_test.dart.
use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Baseline, BoxDecoration, BoxShadow, Center, ConstrainedBox, Container, DecoratedBox,
    DecorationPosition, LayoutBuilder, Padding, Text, TextStyle, Widget, internal::Key,
};

const OUTER: Key = Key::Value(351);
const PROXY: Key = Key::Value(352);
const DETECTOR: Key = Key::Value(353);

fn detector(calls: &Rc<Cell<u32>>, distance: f32) -> Widget {
    let calls = calls.clone();
    Widget::from(LayoutBuilder::new(move |_, _| {
        calls.set(calls.get() + 1);
        Baseline::new(
            distance,
            Text::new("X")
                .text_direction(TextDirection::Ltr)
                .style(TextStyle::default().font_size(4.)),
        )
        .into()
    }))
    .with_key(DETECTOR)
}

fn check_cache(chip: bool) {
    let calls = Rc::new(Cell::new(0));
    let measured = detector(&calls, 20.);
    let min_height = if chip { 32. } else { 56. };
    let constraints = Constraints::new(0., f32::INFINITY, min_height, f32::INFINITY);
    let proxy = if chip {
        Widget::from(
            DecoratedBox::new(ConstrainedBox::new(
                constraints,
                Padding::new(EdgeInsets::symmetric(12., 4.), measured),
            ))
            .background(Color::rgba(204, 204, 204, 255))
            .radius(16.),
        )
    } else {
        Widget::from(
            Container::with_child(measured)
                .padding(EdgeInsets::symmetric(16., 4.))
                .constraints(constraints),
        )
    }
    .with_key(PROXY);

    let mut runtime =
        Runtime::new(Center::new(Widget::from(Baseline::new(100., proxy)).with_key(OUTER)).into())
            .unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let element = |runtime: &Runtime, key| runtime.tree().element_with_key(&key).unwrap();
    let bounds = |runtime: &Runtime, key| {
        runtime
            .tree()
            .element_bounds(element(runtime, key))
            .unwrap()
    };
    let stored_baseline = |runtime: &Runtime, key| {
        runtime
            .tree()
            .baseline(runtime.tree().render_id(element(runtime, key)).unwrap())
    };

    let (_, initial) = runtime.run_frame(viewport).unwrap();
    assert!(initial.laid_out_render_objects > 0);
    assert_eq!(calls.get(), 1);
    let original = element(&runtime, DETECTOR);
    assert_eq!(stored_baseline(&runtime, DETECTOR), Some(20.));
    assert_eq!(stored_baseline(&runtime, PROXY), Some(24.));
    assert_eq!(
        bounds(&runtime, DETECTOR).origin.y - bounds(&runtime, OUTER).origin.y,
        80.
    );
    assert!(bounds(&runtime, PROXY).size.height >= min_height);

    let (_, idle) = runtime.run_frame(viewport).unwrap();
    assert_eq!(idle.laid_out_render_objects, 0);
    assert_eq!(calls.get(), 1);
    assert_eq!(stored_baseline(&runtime, PROXY), Some(24.));

    runtime
        .schedule_update(original, detector(&calls, 24.))
        .unwrap();
    let (_, dirty) = runtime.run_frame(viewport).unwrap();
    assert!(dirty.laid_out_render_objects > 0);
    assert_eq!(calls.get(), 2);
    assert_eq!(element(&runtime, DETECTOR), original);
    assert_eq!(stored_baseline(&runtime, DETECTOR), Some(24.));
    assert_eq!(stored_baseline(&runtime, PROXY), Some(28.));
    assert_eq!(
        bounds(&runtime, DETECTOR).origin.y - bounds(&runtime, OUTER).origin.y,
        76.
    );

    let (_, idle) = runtime.run_frame(viewport).unwrap();
    assert_eq!(idle.laid_out_render_objects, 0);
    assert_eq!(calls.get(), 2);
}

#[test]
fn decoration_and_padding_cache_baseline_until_the_retained_detector_changes() {
    check_cache(true);
}

#[test]
fn container_and_padding_cache_baseline_until_the_retained_detector_changes() {
    check_cache(false);
}

#[test]
fn removing_content_clears_its_baseline_even_while_a_foreground_painter_remains() {
    let scene = |content: bool| -> Widget {
        let decorator = DecoratedBox::empty()
            .decoration(BoxDecoration::new().box_shadow([BoxShadow::default()]))
            .position(DecorationPosition::Foreground);
        if content {
            decorator
                .child(Baseline::new(
                    20.,
                    Text::new("X")
                        .text_direction(TextDirection::Ltr)
                        .style(TextStyle::default().font_size(4.)),
                ))
                .into()
        } else {
            decorator.into()
        }
    };
    let viewport = Constraints::tight(Size::new(80., 60.));
    let mut runtime = Runtime::new(scene(true)).unwrap();
    let element = runtime.tree().root().unwrap();
    runtime.run_frame(viewport).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    assert_eq!(runtime.tree().baseline(render), Some(20.));
    assert_eq!(
        runtime.tree().dry_alphabetic_baseline(render, viewport),
        Some(20.)
    );
    runtime.schedule_update(element, scene(false)).unwrap();
    runtime.run_frame(viewport).unwrap();
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(runtime.tree().baseline(render), None);
    assert_eq!(
        runtime.tree().dry_alphabetic_baseline(render, viewport),
        None
    );
}

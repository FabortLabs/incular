//! Font-size dependent InlineScale layout for the pinned WidgetSpan fixture.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_text::{
    InlineSpan, RichText, TextScaler, TextScalerKind, TextSpan, TextStyle, WidgetSpan,
};
use incular_widgets::{
    RichParagraph, Widget,
    internal::{Key, RenderKind},
};

fn quadratic(size: f32) -> f32 {
    size * size
}

#[test]
fn inline_children_scale_by_their_local_inherited_and_default_font_sizes() {
    let span = TextSpan::new("").children([
        WidgetSpan::new(1).with_style(TextStyle::default().font_size(0.)),
        InlineSpan::from(
            TextSpan::new("")
                .style(TextStyle::default().font_size(20.))
                .child(WidgetSpan::new(2).with_style(TextStyle::default().font_size(10.)))
                .child(WidgetSpan::new(3)),
        ),
        WidgetSpan::new(4).with_style(TextStyle::default().letter_spacing(999.)),
    ]);
    let mut paragraph =
        RichParagraph::new(RichText::new(span).text_scaler(TextScaler::nonlinear(quadratic)))
            .text_direction(TextDirection::Ltr);
    for id in 1..=4 {
        paragraph = paragraph.child(
            id,
            Widget::box_(Size::new(2., 2.), Color::WHITE).with_key(Key::Value(id)),
        );
    }
    let mut runtime = Runtime::new(paragraph.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let tree = runtime.tree();
    for (id, expected) in [0., 10., 20., 14.].into_iter().enumerate() {
        let child = tree.element_with_key(&Key::Value(id as u64 + 1)).unwrap();
        let scale_parent = tree.parent(child).unwrap();
        let scale_render = tree.render_id(scale_parent).unwrap();
        assert!(
            matches!(
                tree.render_object_kind(scale_render),
                Some(RenderKind::InlineScale { scale }) if *scale == expected
            ),
            "inline widget {id}: {:?}",
            tree.render_object_kind(scale_render)
        );
        assert_eq!(
            tree.element_layout_size(scale_parent),
            Some(Size::new(2. * expected, 2. * expected))
        );
        if expected > 0. {
            assert_eq!(
                tree.element_bounds(child).unwrap().size,
                Size::new(2. * expected, 2. * expected)
            );
        }
    }
    tree.verify_invariants().unwrap();
}

#[test]
fn nonlinear_clamping_and_equality_keep_the_underlying_font_size_policy() {
    let scaler = TextScaler::nonlinear(quadratic);
    let proportional = TextScaler::linear(14.);
    assert_eq!(scaler.kind(), TextScalerKind::Nonlinear);
    assert_eq!(scaler.factor(), proportional.factor());
    assert_ne!(scaler, proportional);
    assert_eq!(scaler, TextScaler::nonlinear(quadratic));
    assert_eq!(
        [0., 10., 20.].map(|size| scaler.scale(size)),
        [0., 100., 400.]
    );

    let clamped = scaler.try_clamp(1., 15.).unwrap();
    assert_eq!(
        [0., 10., 20.].map(|size| clamped.scale(size)),
        [0., 100., 300.]
    );
    assert_eq!(clamped.kind(), TextScalerKind::Nonlinear);
    assert_eq!(clamped.try_clamp(0., f32::INFINITY).unwrap(), clamped);
    assert_eq!(
        clamped.try_clamp(17., 20.).unwrap(),
        TextScaler::linear(17.)
    );
}

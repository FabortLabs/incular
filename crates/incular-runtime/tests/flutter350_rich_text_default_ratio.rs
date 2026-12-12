//! The paragraph chooses MediaQuery, otherwise visible View, otherwise 1x.
use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::Size;
use incular_text::{RichText, TextSpan};
use incular_widgets::{
    Directionality, LookupBoundary, MediaQuery, RichParagraph, View, ViewController, ViewId,
    ViewMetrics, Widget, internal::WidgetTree,
};

fn paragraph() -> Widget {
    Widget::from(
        RichParagraph::new(RichText::new(TextSpan::new("Hello")))
            .text_direction(TextDirection::Ltr),
    )
    .with_key("ratio paragraph")
}

fn metrics(ratio: f64) -> ViewMetrics {
    ViewMetrics::new((800. * ratio) as u32, (600. * ratio) as u32, ratio)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn current(tree: &WidgetTree) -> f64 {
    let label = tree.element_with_key(&"ratio paragraph".into()).unwrap();
    tree.paragraph_device_pixel_ratio(label).unwrap()
}

#[test]
fn an_inherited_media_query_precedes_view_metrics_and_updates_in_place() {
    let media = |ratio| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                scale_factor: ratio,
                ..RuntimeEnvironment::default()
            },
            paragraph(),
        ))
    };
    let view = ViewController::new(ViewId::PRIMARY, metrics(2.), RuntimeEnvironment::default());
    let scene = |ratio| View::with_controller(view.clone(), media(ratio)).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(3.)).unwrap();
    frame(&mut tree);
    let label = tree.element_with_key(&"ratio paragraph".into());
    assert_eq!(current(&tree), 3.);
    tree.update(root, scene(4.)).unwrap();
    frame(&mut tree);
    assert_eq!(current(&tree), 4.);
    assert_eq!(tree.element_with_key(&"ratio paragraph".into()), label);
}

#[test]
fn view_metrics_supply_the_ratio_without_media_query_and_update_in_place() {
    let view = ViewController::new(ViewId::PRIMARY, metrics(3.), RuntimeEnvironment::default());
    let mut tree = WidgetTree::new();
    tree.mount(
        View::with_controller(view.clone(), paragraph())
            .without_media_query()
            .into(),
    )
    .unwrap();
    frame(&mut tree);
    let label = tree.element_with_key(&"ratio paragraph".into());
    assert_eq!(current(&tree), 3.);
    assert!(view.update_metrics(metrics(4.)));
    frame(&mut tree);
    assert_eq!(current(&tree), 4.);
    assert_eq!(tree.element_with_key(&"ratio paragraph".into()), label);
}

#[test]
fn a_view_hidden_by_a_lookup_boundary_cannot_supply_the_ratio() {
    let view = ViewController::new(ViewId::PRIMARY, metrics(3.), RuntimeEnvironment::default());
    let child = LookupBoundary::new(Directionality::new(TextDirection::Ltr, paragraph()));
    let mut tree = WidgetTree::new();
    tree.set_environment(RuntimeEnvironment {
        scale_factor: 3.,
        ..RuntimeEnvironment::default()
    });
    tree.mount(
        View::with_controller(view, child)
            .without_media_query()
            .into(),
    )
    .unwrap();
    frame(&mut tree);
    assert_eq!(current(&tree), 1.);
}

#[test]
fn a_lookup_boundary_does_not_hide_the_media_query_ratio() {
    let view = ViewController::new(ViewId::PRIMARY, metrics(3.), RuntimeEnvironment::default());
    let view = View::with_controller(view, LookupBoundary::new(paragraph())).without_media_query();
    let child = MediaQuery::new(
        RuntimeEnvironment {
            scale_factor: 4.,
            ..RuntimeEnvironment::default()
        },
        view,
    );
    let mut tree = WidgetTree::new();
    tree.mount(child.into()).unwrap();
    frame(&mut tree);
    assert_eq!(current(&tree), 4.);
}

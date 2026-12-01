//! Container descriptor behavior tests.

use incular_config::{Clip, Constraints, EdgeInsets};
use incular_core::{Color, Size, Transform};
use incular_widgets::{Container, DecoratedBox, Text, Widget, internal::WidgetTree};

#[test]
fn constructors_and_empty_builder_share_the_same_defaults() {
    let default = Container::default();

    assert_eq!(Container::new(), default);
    assert_eq!(Container::empty(), default);
    assert_eq!(Container::builder().build(), default);
    assert_eq!(default.child, None);
    assert_eq!(default.alignment, None);
    assert_eq!(default.padding, None);
    assert_eq!(default.margin, None);
    assert_eq!(default.color, None);
    assert_eq!(default.background, None);
    assert_eq!(default.border, None);
    assert_eq!(default.radius, incular_rendering::CornerRadii::default());
    assert_eq!(default.constraints, None);
    assert_eq!(default.width, None);
    assert_eq!(default.height, None);
    assert_eq!(default.transform, None);
    assert_eq!(default.clip_behavior, Clip::None);
    assert_eq!(Container::builder().build().clip_behavior, Clip::None);
}

#[test]
fn builder_accepts_text_and_existing_widget_values() {
    let text = Container::builder().child(Text::new("hello")).build();
    assert_eq!(
        text.child.as_ref().and_then(Widget::text_if_any),
        Some(String::from("hello"))
    );

    let widget = Widget::box_(Size::ZERO, Color::TRANSPARENT);
    let existing_widget = Container::builder().child(widget.clone()).build();
    assert_eq!(existing_widget.child, Some(widget));
}

#[test]
fn builder_accepts_arbitrary_into_widget_children() {
    let decorated = DecoratedBox::new(Text::new("decorated"));
    let container = Container::builder().child(decorated).build();

    assert!(container.child.is_some());
}

#[test]
fn struct_literals_require_explicit_widget_conversion() {
    let container = Container {
        child: Some(Text::new("literal").into()),
        ..Default::default()
    };

    assert_eq!(
        container.child.as_ref().and_then(Widget::text_if_any),
        Some(String::from("literal"))
    );
}

#[test]
fn fluent_child_apis_accept_widgets() {
    let with_child = Container::with_child(Text::new("fluent"));
    let fluent = Container::empty().child(Text::new("fluent"));

    assert_eq!(
        with_child.child.as_ref().and_then(Widget::text_if_any),
        Some(String::from("fluent"))
    );
    assert_eq!(
        fluent.child.as_ref().and_then(Widget::text_if_any),
        Some(String::from("fluent"))
    );
}

#[test]
fn lowering_preserves_the_outer_wrapper_order() {
    let decorated: Widget = Container::builder()
        .child(Text::new("child"))
        .padding(EdgeInsets::all(4.0))
        .color(Color::WHITE)
        .clip_behavior(Clip::None)
        .build()
        .into();
    assert_eq!(decorated.debug_type_name(), "DecoratedBox");

    let constrained: Widget = Container::builder()
        .child(Text::new("child"))
        .padding(EdgeInsets::all(4.0))
        .width(120.0)
        .clip_behavior(Clip::None)
        .build()
        .into();
    assert_eq!(constrained.debug_type_name(), "ConstrainedBox");

    let margin: Widget = Container::builder()
        .child(Text::new("child"))
        .width(120.0)
        .margin(EdgeInsets::all(8.0))
        .clip_behavior(Clip::None)
        .build()
        .into();
    assert_eq!(margin.debug_type_name(), "Padding");

    let transformed: Widget = Container::builder()
        .child(Text::new("child"))
        .margin(EdgeInsets::all(8.0))
        .transform(Transform::IDENTITY)
        .clip_behavior(Clip::None)
        .build()
        .into();
    assert_eq!(transformed.debug_type_name(), "Transform");

    let clipped: Widget = Container::builder()
        .child(Text::new("child"))
        .clip_behavior(Clip::AntiAlias)
        .build()
        .into();
    assert_eq!(clipped.debug_type_name(), "ClipRect");

    let rounded: Widget = Container::builder()
        .child(Text::new("child"))
        .radius(incular_rendering::CornerRadii::uniform(8.0))
        .clip_behavior(Clip::AntiAlias)
        .build()
        .into();
    assert_eq!(rounded.debug_type_name(), "ClipRRect");
}

#[test]
fn a_no_op_container_keeps_its_child_content_sized_without_clipping() {
    let text =
        Widget::from(Text::new("content").text_direction(incular_config::TextDirection::Ltr))
            .with_key("content text");
    let widget = Widget::from(
        Container::builder()
            .child(text)
            .clip_behavior(Clip::None)
            .build(),
    )
    .with_key("container");
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).unwrap();
    tree.layout(Constraints::loose(Size::new(300., 120.)))
        .unwrap();
    let child = tree.element_with_key(&"content text".into()).unwrap();
    assert_ne!(
        root, child,
        "container and child keep independent identities"
    );
    let content = tree.element_layout_size(child).unwrap();
    assert!(content.width > 0. && content.width < 300.);
    assert_eq!(tree.element_layout_size(root), Some(content));
    assert!(tree.paint().commands().iter().all(|command| {
        !matches!(
            command,
            incular_rendering::PaintCommand::PushClip { .. }
                | incular_rendering::PaintCommand::PushClipPath { .. }
                | incular_rendering::PaintCommand::PushClipRRect { .. }
                | incular_rendering::PaintCommand::PushClipOval { .. }
                | incular_rendering::PaintCommand::Border { .. }
        )
    }));
}

#[test]
fn empty_container_fills_only_bounded_axes() {
    let widget: Widget = Container::builder()
        .clip_behavior(Clip::None)
        .build()
        .into();

    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).expect("mount");
    for (constraints, expected) in [
        (
            Constraints::loose(Size::new(120.0, 90.0)),
            Size::new(120.0, 90.0),
        ),
        (
            Constraints::new(0.0, 120.0, 8.0, f32::INFINITY),
            Size::new(120.0, 8.0),
        ),
        (Constraints::unbounded(), Size::ZERO),
    ] {
        tree.layout(constraints).expect("layout");
        assert_eq!(tree.element_geometry(root).unwrap().1, expected);
    }
}

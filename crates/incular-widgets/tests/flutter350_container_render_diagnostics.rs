//! Inspect measured container geometry and canvas balance, not type names.
use incular_config::{Alignment, Constraints, EdgeInsets};
use incular_core::{
    Color, DiagnosticLevel, DiagnosticsSerializationOptions, Offset, Rect, Size, Transform,
};
use incular_rendering::{Canvas, UnbalancedCanvas};
use incular_widgets::{Align, BoxDecoration, Container, Widget, internal::WidgetTree};

fn container(width: f32) -> Container {
    let content = Widget::from(
        Container::new()
            .width(25.)
            .height(33.)
            .decoration(BoxDecoration::new().color(Color::rgba(255, 255, 0, 255))),
    )
    .with_key("diagnostic child");
    Container::with_child(content)
        .alignment(Alignment::BOTTOM_RIGHT)
        .padding(EdgeInsets::all(7.))
        .color(Color::rgba(0, 255, 0, 255))
        .foreground_decoration(BoxDecoration::new().color(Color::rgba(0, 0, 255, 127)))
        .width(width)
        .height(76.)
        .constraints(Constraints::new(50., 55., 78., 82.))
        .margin(EdgeInsets::all(5.))
}

#[test]
fn container_diagnostics_report_the_measured_tree_and_filter_layout_state() {
    let first = container(53.);
    let descriptor = format!("{first:?}");
    assert_eq!(descriptor.lines().count(), 1);
    assert!(descriptor.contains("53"));
    let child = Widget::from(first).with_key("diagnostic container");
    let mut tree = WidgetTree::new();
    tree.mount(Align::new(Alignment::TOP_LEFT, child).into())
        .unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    tree.layout(frame).unwrap();
    let _ = tree.paint();
    let outer = tree
        .element_with_key(&"diagnostic container".into())
        .unwrap();
    let inner = tree.element_with_key(&"diagnostic child".into()).unwrap();
    let bounds = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    assert_eq!(tree.element_bounds(outer), Some(bounds(0., 0., 63., 88.)));
    assert_eq!(tree.element_bounds(inner), Some(bounds(26., 43., 25., 33.)));

    let diagnostics = tree.element_diagnostics(outer).unwrap();
    for level in [
        DiagnosticLevel::Info,
        DiagnosticLevel::Debug,
        DiagnosticLevel::Fine,
        DiagnosticLevel::Hidden,
    ] {
        let output = diagnostics.to_string_deep(level);
        assert!(output.lines().count() > 3);
        assert!(
            output.contains("size") && output.contains("constraints") && output.contains("offset"),
            "{output}"
        );
        assert_eq!(
            output.contains("needsLayout"),
            level <= DiagnosticLevel::Debug
        );
        assert_eq!(
            output.contains("renderId"),
            level == DiagnosticLevel::Hidden
        );
    }
    let size_prop = |tree: &WidgetTree, id| {
        tree.element_diagnostics(id)
            .unwrap()
            .properties()
            .iter()
            .filter_map(|prop| {
                let json = prop.to_json(DiagnosticsSerializationOptions::default(), &());
                (json["name"] == "size").then(|| json["description"].as_str().unwrap().to_owned())
            })
            .next()
            .expect("measured size")
    };
    assert_eq!(
        size_prop(&tree, outer),
        format!("{:?}", Size::new(63., 88.))
    );
    assert_eq!(
        size_prop(&tree, inner),
        format!("{:?}", Size::new(25., 33.))
    );

    tree.update(
        outer,
        Widget::from(container(54.)).with_key("diagnostic container"),
    )
    .unwrap();
    tree.layout(frame).unwrap();
    assert_eq!(tree.element_bounds(outer), Some(bounds(0., 0., 64., 88.)));
    assert_eq!(tree.element_bounds(inner), Some(bounds(27., 43., 25., 33.)));
    assert_eq!(
        size_prop(&tree, outer),
        format!("{:?}", Size::new(64., 88.))
    );
    assert_eq!(
        size_prop(&tree, inner),
        format!("{:?}", Size::new(25., 33.))
    );
}

#[test]
fn canvas_diagnostics_distinguish_two_unclosed_saves_from_an_extra_restore() {
    let box_ = Rect::from_origin_size(Offset::ZERO, Size::new(53., 78.));
    let mut painter = Canvas::default();
    assert_eq!(painter.save_depth(), 0);
    painter.save_transform(Transform::translation(Offset::new(1., 2.)));
    painter.save_clip(box_);
    painter.rect(box_, Color::WHITE);
    assert_eq!(painter.save_depth(), 2);
    let error = painter.try_finish().unwrap_err();
    assert_eq!(error, UnbalancedCanvas::UnclosedSaves { count: 2 });
    assert!(
        error
            .to_string()
            .contains("expected save depth 0 on finish, found 2")
    );

    let mut painter = Canvas::default();
    let error = painter.try_restore().unwrap_err();
    assert_eq!(error, UnbalancedCanvas::RestoreWithoutSave);
    assert!(error.to_string().contains("cannot restore at save depth 0"));
    painter.rect(box_, Color::WHITE);
    assert_eq!(painter.try_finish().unwrap().commands().len(), 1);
}

//! Pinned Flutter error_widget_test.dart: failures stay inside their subtree.
#![cfg(panic = "unwind")]

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, EdgeInsets, StackFit, TextDirection};
use incular_core::{Color, FlutterError, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_widgets::{
    Builder, Center, Container, ErrorWidget, Positioned, SizedBox, Stack, Widget,
    internal::{Key, WidgetTree},
};

const PRIMARY: &str = "Oh no, there was a crash!!1";
const SECONDARY: &str = "Crash during debugFillProperties";
const RED: Color = Color::rgba(255, 0, 0, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);

type Messages = Rc<RefCell<Vec<String>>>;

fn layout(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(600., 400.)))
        .unwrap();
    tree.paint()
}

fn rgb(frame: &DisplayList, expected: Color) -> bool {
    frame.expanded().commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color, .. }
            | PaintCommand::HardEdgeRect { color, .. }
            | PaintCommand::RRect { brush: Brush::Solid(color), .. }
            if *color == expected
        )
    })
}

fn scene(failing: bool) -> Widget {
    let content: Widget = if failing {
        Builder::new(|_| panic!("{PRIMARY}")).into()
    } else {
        Builder::new(|_| SizedBox::square(12.).into()).into()
    };
    scene_with_content(content)
}

fn scene_with_content(content: Widget) -> Widget {
    let parent = Widget::from(
        Container::with_child(content)
            .color(RED)
            .padding(EdgeInsets::all(10.)),
    )
    .with_key("preserved container");
    Stack::new([
        parent,
        Positioned::new(Widget::box_(Size::new(10., 10.), GREEN).with_key("unrelated sibling"))
            .right(0.)
            .bottom(0.)
            .width(10.)
            .height(10.)
            .into(),
    ])
    .text_direction(TextDirection::Ltr)
    .fit(StackFit::Expand)
    .into()
}

fn glyphs(frame: &DisplayList) -> Vec<u32> {
    frame
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.iter()),
            _ => None,
        })
        .flatten()
        .map(|glyph| u32::from(glyph.id))
        .collect()
}

#[test]
fn a_build_panic_reports_its_message_draws_a_fallback_and_preserves_the_mounted_parent() {
    let reports = Messages::default();
    let fallback = Messages::default();
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            ErrorWidget::with_builder(
                {
                    let fallback = fallback.clone();
                    move |details| {
                        let message = details.summary().as_str().to_owned();
                        fallback.borrow_mut().push(message.clone());
                        ErrorWidget::with_message(message).into()
                    }
                },
                || {
                    let mut tree = WidgetTree::new();
                    let root = tree.mount(scene(true)).unwrap();
                    let frame = layout(&mut tree);
                    let parent = tree
                        .element_with_key(&Key::from("preserved container"))
                        .unwrap();
                    let sibling = tree
                        .element_with_key(&Key::from("unrelated sibling"))
                        .unwrap();
                    assert!(rgb(&frame, RED) && rgb(&frame, GREEN));
                    assert!(
                        frame
                            .expanded()
                            .commands()
                            .iter()
                            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { .. }))
                    );
                    assert_eq!(*fallback.borrow(), [PRIMARY]);
                    assert_eq!(*reports.borrow(), [PRIMARY]);

                    let _ = layout(&mut tree);
                    assert_eq!(
                        *reports.borrow(),
                        [PRIMARY],
                        "unchanged fallback is not reported again"
                    );

                    tree.update(root, scene(false)).unwrap();
                    let recovered = layout(&mut tree);
                    assert!(rgb(&recovered, RED) && rgb(&recovered, GREEN));
                    assert!(
                        !recovered
                            .expanded()
                            .commands()
                            .iter()
                            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { .. }))
                    );
                    assert_eq!(
                        tree.element_with_key(&Key::from("preserved container")),
                        Some(parent)
                    );
                    assert_eq!(
                        tree.element_with_key(&Key::from("unrelated sibling")),
                        Some(sibling)
                    );
                    assert_eq!(*reports.borrow(), [PRIMARY]);
                },
            );
        },
    );
}

#[test]
fn a_panicking_error_widget_factory_reports_the_new_failure_and_uses_the_default_surface() {
    let mut reference = WidgetTree::new();
    reference
        .mount(scene_with_content(
            ErrorWidget::with_message(SECONDARY).into(),
        ))
        .unwrap();
    let expected_message = glyphs(&layout(&mut reference));
    assert!(!expected_message.is_empty());

    let reports = Messages::default();
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            ErrorWidget::with_builder(
                |_| panic!("{SECONDARY}"),
                || {
                    let mut tree = WidgetTree::new();
                    tree.mount(scene(true)).unwrap();
                    let frame = layout(&mut tree);
                    assert!(rgb(&frame, RED) && rgb(&frame, GREEN));
                    assert!(
                        frame
                            .expanded()
                            .commands()
                            .iter()
                            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { .. }))
                    );
                    assert_eq!(
                        glyphs(&frame),
                        expected_message,
                        "the secondary message is actually painted"
                    );
                    assert_eq!(*reports.borrow(), [PRIMARY, SECONDARY]);
                    assert!(
                        tree.element_with_key(&Key::from("preserved container"))
                            .is_some()
                    );
                },
            );
        },
    );
}

#[test]
fn an_error_widget_at_zero_size_completes_layout_and_paint() {
    let error = Widget::from(ErrorWidget::with_message("Exception")).with_key("zero error");
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(SizedBox::shrink().child(error)).into())
        .unwrap();
    let _ = layout(&mut tree);
    let id = tree.element_with_key(&Key::from("zero error")).unwrap();
    assert_eq!(tree.element_layout_size(id), Some(Size::ZERO));
}

#[test]
fn a_custom_error_builder_can_replace_a_failed_builder_with_ordinary_text() {
    use incular_widgets::Text;

    let expected = {
        let mut tree = WidgetTree::new();
        tree.mount(
            SizedBox::new()
                .child(Text::new("oopsie!").text_direction(TextDirection::Ltr))
                .into(),
        )
        .unwrap();
        glyphs(&layout(&mut tree))
    };
    assert!(!expected.is_empty());

    let reports = Messages::default();
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            ErrorWidget::with_builder(
                |details| {
                    assert_eq!(details.summary().as_str(), "test");
                    Widget::from(Text::new("oopsie!").text_direction(TextDirection::Ltr))
                        .with_key("custom error text")
                },
                || {
                    let mut tree = WidgetTree::new();
                    let child = Builder::new(|_| panic!("test"));
                    tree.mount(SizedBox::new().child(child).into()).unwrap();
                    let frame = layout(&mut tree);
                    assert_eq!(glyphs(&frame), expected);
                    assert!(
                        tree.element_with_key(&Key::from("custom error text"))
                            .is_some()
                    );
                    assert_eq!(*reports.borrow(), ["test"]);
                },
            );
        },
    );
}

#[test]
fn a_custom_empty_error_message_draws_its_surface_without_any_glyphs() {
    let reports = Messages::default();
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            ErrorWidget::with_builder(
                |_| Widget::from(ErrorWidget::with_message("")).with_key("empty error"),
                || {
                    let mut tree = WidgetTree::new();
                    let child = Builder::new(|_| panic!("test"));
                    tree.mount(SizedBox::new().child(child).into()).unwrap();
                    let frame = layout(&mut tree);
                    assert!(glyphs(&frame).is_empty());
                    let id = tree.element_with_key(&Key::from("empty error")).unwrap();
                    assert_eq!(tree.element_layout_size(id), Some(Size::new(600., 400.)));
                    assert!(frame.expanded().commands().iter().any(|command| matches!(
                        command,
                        PaintCommand::Rect { rect, .. }
                            if *rect == incular_core::Rect::from_origin_size(incular_core::Offset::ZERO, Size::new(600., 400.))
                    )));
                    assert_eq!(*reports.borrow(), ["test"]);
                },
            );
        },
    );
}

#[cfg(debug_assertions)]
#[test]
fn recovered_builds_report_the_actual_builder_callsite_without_a_native_stack_dump() {
    use incular_core::FlutterStructuredErrorReporter;
    use incular_widgets::{LayoutBuilder, Opacity};

    let report_line = line!() + 1;
    let builder = Builder::new(|_| panic!("nested widget build failed"));
    let layout_line = line!() + 1;
    let layout_builder = LayoutBuilder::new(|_, _| panic!("nested layout build failed"));
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_presenter(
        {
            let reports = reports.clone();
            let reporter = FlutterStructuredErrorReporter::new();
            move |details| {
                let event = reporter.event(details);
                reports.borrow_mut().push(event);
            }
        },
        || {
            for child in [Widget::from(builder), Widget::from(layout_builder)] {
                let mut tree = WidgetTree::new();
                tree.mount(scene_with_content(Opacity::new(0.5, child).into()))
                    .unwrap();
                let frame = layout(&mut tree);
                assert!(rgb(&frame, GREEN), "the healthy sibling remains painted");
                tree.verify_invariants().unwrap();
            }
        },
    );
    let reports = reports.borrow();
    assert_eq!(reports.len(), 2);
    for (event, (line, message)) in reports.iter().zip([
        (report_line, "nested widget build failed"),
        (layout_line, "nested layout build failed"),
    ]) {
        let properties = event["properties"].as_array().unwrap();
        let source = format!("The builder was created at {}:{line}:", file!());
        let descriptions: Vec<_> = properties
            .iter()
            .filter_map(|property| property["description"].as_str())
            .collect();
        assert_eq!(
            descriptions
                .iter()
                .filter(|text| text.starts_with(&source))
                .count(),
            1,
            "{descriptions:?}"
        );
        assert!(descriptions.contains(&message), "{descriptions:?}");
        assert!(
            !properties
                .iter()
                .any(|property| property["type"] == "DiagnosticsStackTrace")
        );
    }
}

//! Stateful text updates across a retained view, independent windows, and an anchor.
use std::{cell::RefCell, rc::Rc};

use incular_accessibility::MobileAccessibilityProjection;
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, ValueNotifier, time::Instant};
use incular_platform::{WindowId, WindowOptions};
use incular_rendering::PaintCommand;
use incular_runtime::{Application, Runtime, Signal};
use incular_widgets::{
    Builder, Directionality, SizedBox, Text, View, ViewAnchor, ViewId, Widget, internal::RenderKind,
};

type Mounts = Rc<RefCell<Vec<ValueNotifier<&'static str>>>>;
const BOUNDS: Size = Size {
    width: 800.,
    height: 600.,
};

fn stateful_word(mounts: &Mounts) -> Widget {
    Widget::with_mounted_value(
        {
            let mounts = mounts.clone();
            move || {
                let value = ValueNotifier::new("Hello");
                mounts.borrow_mut().push(value.clone());
                value
            }
        },
        |value, _| Widget::from(Text::new(value.value())).with_key("word"),
    )
}

fn directional(widget: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, widget).into()
}

#[test]
fn local_word_updates_survive_wrapping_and_unwrapping_the_same_view() {
    let mounts = Mounts::default();
    let view = Widget::from(View::new(
        ViewId::new(71),
        directional(stateful_word(&mounts)),
    ));
    let root = |wrap| {
        let view = view.clone();
        Builder::new(move |_| {
            if wrap {
                SizedBox::new().child(view.clone()).into()
            } else {
                view.clone()
            }
        })
        .into()
    };
    let mut runtime = Runtime::new(root(false)).unwrap();
    let mut expected_element = None;
    let mut expected_render = None;
    let mut check = |runtime: &mut Runtime, expected| {
        let (paint, _) = runtime.run_frame(Constraints::tight(BOUNDS)).unwrap();
        assert!(paint.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty())
        }));
        let tree = runtime.tree();
        let element = tree.element_with_key(&"word".into()).unwrap();
        let render = tree.render_id(element).unwrap();
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::Text { text, .. }) if text == expected
        ));
        assert_eq!(*expected_element.get_or_insert(element), element);
        assert_eq!(*expected_render.get_or_insert(render), render);
        assert_eq!(mounts.borrow().len(), 1);
    };
    check(&mut runtime, "Hello");
    let value = mounts.borrow()[0].clone();
    value.set_value("World");
    check(&mut runtime, "World");
    let id = runtime.tree().root().unwrap();
    runtime.schedule_update(id, root(true)).unwrap();
    check(&mut runtime, "World");
    value.set_value("FooBar");
    runtime.schedule_update(id, root(false)).unwrap();
    check(&mut runtime, "FooBar");
}

fn rendered_word(app: &mut Application, id: WindowId, expected: &str) {
    app.set_semantics_enabled(id, true);
    let (paint, _) = app
        .run_window_frame_at(id, Constraints::tight(BOUNDS), Instant::now())
        .unwrap()
        .unwrap();
    let glyph_count: usize = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
            _ => None,
        })
        .sum();
    assert_eq!(glyph_count, expected.chars().count(), "{id:?}: {expected}");
    let frame = app
        .sync_semantics_projection(id, &mut MobileAccessibilityProjection::new())
        .unwrap();
    let labels: Vec<_> = frame
        .nodes
        .iter()
        .filter_map(|n| n.semantic.label.as_deref())
        .collect();
    assert_eq!(labels, [expected], "{id:?}");
}

#[test]
fn independent_window_words_update_without_rebuilding_each_others_views() {
    let primary = Mounts::default();
    let secondary = Mounts::default();
    let wrap_secondary = Signal::new(false);
    let first = Widget::from(View::new(
        ViewId::new(101),
        directional(stateful_word(&primary)),
    ));
    let second = Widget::from(View::new(
        ViewId::new(102),
        directional(stateful_word(&secondary)),
    ));
    let mut app = Application::new(move |_| first.clone()).unwrap();
    let a = app.primary_window();
    let b = app
        .open_window_with(WindowOptions::default(), {
            let wrap_secondary = wrap_secondary.clone();
            move |_| {
                if wrap_secondary.get() {
                    SizedBox::new().child(second.clone()).into()
                } else {
                    second.clone()
                }
            }
        })
        .unwrap()
        .id();
    rendered_word(&mut app, a, "Hello");
    rendered_word(&mut app, b, "Hello");
    let value_a = primary.borrow()[0].clone();
    let value_b = secondary.borrow()[0].clone();

    value_a.set_value("Guten");
    value_b.set_value("Tag");
    rendered_word(&mut app, a, "Guten");
    rendered_word(&mut app, b, "Tag");
    value_b.set_value("Abend");
    rendered_word(&mut app, b, "Abend");
    rendered_word(&mut app, a, "Guten");
    value_b.set_value("Morgen");
    wrap_secondary.set(true);
    rendered_word(&mut app, b, "Morgen");
    rendered_word(&mut app, a, "Guten");
    assert_eq!(app.active_window_ids(), [a, b]);
    assert_eq!(primary.borrow().len(), 1);
    assert_eq!(secondary.borrow().len(), 1);
}

#[test]
fn mounted_anchor_updates_each_side_and_keeps_side_state_when_the_body_moves() {
    let body = Mounts::default();
    let side = Mounts::default();
    let wrap_body = Signal::new(false);
    let wrap_side = Signal::new(false);
    let anchor_body = directional(stateful_word(&body));
    let side_content = directional(stateful_word(&side));
    let view = View::new(ViewId::new(106), side_content.clone());
    let mut app = Application::new({
        let wrap_body = wrap_body.clone();
        let wrap_side = wrap_side.clone();
        move |_| {
            let side = view.clone();
            // The auxiliary host gets a real descriptor update. This box
            // changes the view's content ancestry, not its native owner ID.
            let side = if wrap_side.get() {
                View::with_controller(
                    side.controller(),
                    SizedBox::new().child(side_content.clone()),
                )
            } else {
                side
            };
            let anchor = ViewAnchor::with_view(side, anchor_body.clone());
            if wrap_body.get() {
                SizedBox::new().child(anchor).into()
            } else {
                anchor.into()
            }
        }
    })
    .unwrap();
    let a = app.primary_window();
    rendered_word(&mut app, a, "Hello");
    let b = app.auxiliary_window_ids(a)[0];
    rendered_word(&mut app, b, "Hello");
    let value_a = body.borrow()[0].clone();
    let value_b = side.borrow()[0].clone();
    value_a.set_value("Guten");
    value_b.set_value("Tag");
    rendered_word(&mut app, a, "Guten");
    rendered_word(&mut app, b, "Tag");
    value_b.set_value("Abend");
    rendered_word(&mut app, b, "Abend");
    rendered_word(&mut app, a, "Guten");
    value_a.set_value("Schönen");
    rendered_word(&mut app, a, "Schönen");
    rendered_word(&mut app, b, "Abend");

    value_b.set_value("Tag");
    wrap_side.set(true);
    rendered_word(&mut app, a, "Schönen");
    assert_eq!(app.auxiliary_window_ids(a), [b]);
    rendered_word(&mut app, b, "Hello");
    let remounted_side = side.borrow()[1].clone();
    remounted_side.set_value("Morgen");
    rendered_word(&mut app, b, "Morgen");
    let _ = app.take_native_window_commands();

    wrap_body.set(true);
    rendered_word(&mut app, a, "Hello");
    let _ = app.take_native_window_commands();
    let c = app.auxiliary_window_ids(a)[0];
    assert_eq!(c, b);
    rendered_word(&mut app, c, "Morgen");
    assert_eq!(body.borrow().len(), 2);
    assert_eq!(side.borrow().len(), 2);
}

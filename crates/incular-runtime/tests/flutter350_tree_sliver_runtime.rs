//! Programmatic tree changes must wake an otherwise-idle viewport.

use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Sliver, TreeSliver, TreeSliverNode, Widget, internal::Key,
};

#[test]
fn no_motion_controller_changes_request_one_frame_for_the_owning_runtime() {
    let parent = TreeSliverNode::new("parent").with_children([TreeSliverNode::new("child")]);
    let parent_id = parent.id();
    let sliver = TreeSliver::new(vec![parent], |node, _| {
        Widget::box_(Size::new(30., 40.), Color::WHITE).with_key(*node.content())
    })
    .duration(Duration::ZERO);
    let controller = sliver.controller();
    let mut runtime =
        Runtime::new(CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).into()).unwrap();
    let mut unrelated = Runtime::new(Widget::box_(Size::new(30., 30.), Color::WHITE)).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let time = Instant::now();
    runtime.run_frame_at(host, time).unwrap();
    unrelated.run_frame_at(host, time).unwrap();

    let child = |runtime: &Runtime| runtime.tree().element_with_key(&Key::from("child"));
    assert!(child(&runtime).is_none());
    assert!(!runtime.frame_requested());
    assert!(!unrelated.frame_requested());

    assert!(controller.expand_node_at(parent_id, time + Duration::from_millis(16)));
    assert!(
        runtime.frame_requested(),
        "an idle tree needs a new frame even with no ticker"
    );
    assert!(
        !unrelated.frame_requested(),
        "demand belongs to the viewport being changed"
    );
    assert!(
        child(&runtime).is_none(),
        "nothing paints until the requested frame"
    );
    runtime
        .run_frame_at(host, time + Duration::from_millis(16))
        .unwrap();
    let mounted = child(&runtime).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(mounted).unwrap().origin.y,
        40.
    );
    assert!(!runtime.frame_requested());

    assert!(!controller.expand_node_at(parent_id, time + Duration::from_millis(17)));
    assert!(
        !runtime.frame_requested(),
        "expanding an already-open node is a no-op"
    );
    controller.collapse_all_at(time + Duration::from_millis(32));
    assert!(runtime.frame_requested());
    runtime
        .run_frame_at(host, time + Duration::from_millis(32))
        .unwrap();
    assert!(child(&runtime).is_none());
    assert!(!runtime.frame_requested());

    incular_animation::scheduler::add_post_frame_callback(move |stamp| {
        controller.expand_all_at(stamp);
    });
    let (_, stats) = runtime
        .run_frame_at(host, time + Duration::from_millis(48))
        .unwrap();
    assert!(stats.requested_another_frame);
    assert!(child(&runtime).is_none());
    assert!(!unrelated.frame_requested());
    runtime
        .run_frame_at(host, time + Duration::from_millis(64))
        .unwrap();
    assert!(child(&runtime).is_some());
    assert!(!runtime.frame_requested());
}

fn stock_roots() -> Vec<TreeSliverNode<&'static str>> {
    let node = TreeSliverNode::new;
    vec![
        node("First"),
        node("Second").with_children([node("alpha"), node("beta"), node("kappa")]),
        node("Third")
            .with_children([node("gamma"), node("delta"), node("epsilon")])
            .expanded(true),
        node("Fourth"),
    ]
}

#[test]
fn stock_rows_inherit_text_style_and_reserve_the_flutter_label_inset() {
    use incular_core::{Offset, Rect};
    use incular_widgets::{
        DefaultTextStyle, Directionality, TextDirection, TextStyle, TreeSliverIndentation,
    };

    const FAMILY: &str = "Pinned TreeSliver row Ahem";
    let font = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    let Ok(bytes) = std::fs::read(font) else {
        eprintln!("Pinned Flutter Ahem unavailable; stock-row text comparison not run.");
        return;
    };
    incular_text::register_application_font_as(FAMILY, bytes);
    for (indentation, child_x, extent) in [
        (TreeSliverIndentation::Standard, 56., 40.),
        (TreeSliverIndentation::None, 46., 40.),
        (TreeSliverIndentation::Fixed(50.), 96., 40.),
        (TreeSliverIndentation::Standard, 56., 100.),
    ] {
        let sliver = TreeSliver::from_nodes(stock_roots()).indentation(indentation);
        let sliver = if extent == 100. {
            sliver.row_extent_builder(move |_| extent)
        } else {
            sliver
        };
        let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
        let style = TextStyle::new()
            .font_family(FAMILY)
            .font_size(48.)
            .font_weight(incular_text::FontWeight::W900)
            .color(Color::BLACK)
            .decoration(incular_text::TextDecoration::UNDERLINE)
            .decoration_style(incular_text::TextDecorationStyle::Double)
            .decoration_color(Color::rgba(255, 255, 0, 255));
        let scene = Directionality::new(TextDirection::Ltr, DefaultTextStyle::new(style, view));
        let mut runtime = Runtime::new(scene.into()).unwrap();
        let _semantics = runtime.ensure_semantics();
        let (picture, _) = runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), Instant::now())
            .unwrap();

        // The frame paints both branch arrows and the visible labels in
        // source order. "Fourth" is still cached but cannot draw at y=600.
        let glyph_counts: Vec<_> = picture
            .commands()
            .iter()
            .filter_map(|command| match command {
                incular_rendering::PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
                _ => None,
            })
            .collect();
        let mut expected = vec![5, 1, 6, 1, 5, 5, 5, 7];
        if extent == 40. {
            expected.push(6);
        }
        assert_eq!(glyph_counts, expected, "{indentation:?}, {extent}px");

        let tree = runtime.tree().semantics();
        for (index, label) in [
            "First", "Second", "Third", "gamma", "delta", "epsilon", "Fourth",
        ]
        .into_iter()
        .enumerate()
        {
            if extent == 100. && label == "Fourth" {
                continue;
            }
            let node = tree
                .iter()
                .map(|(_, node)| node)
                .find(|node| node.label.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("no semantic text for {label}"));
            let x = if (3..=5).contains(&index) {
                child_x
            } else {
                46.
            };
            assert_eq!(
                node.bounds,
                Rect::from_origin_size(
                    Offset::new(
                        x,
                        if extent == 40. { 8. } else { 26. } + extent * index as f32
                    ),
                    Size::new(
                        label.len() as f32 * 48.,
                        if extent == 40. { 24. } else { 48. }
                    ),
                ),
                "{label}, {indentation:?}"
            );
        }
        assert!(
            !tree
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("alpha"))
        );
    }
}

#[test]
fn only_the_stock_branch_arrow_toggles_expansion() {
    use incular_core::{Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::{Directionality, RawPointerEvent, TextDirection};

    let sliver = TreeSliver::from_nodes(stock_roots()).duration(Duration::ZERO);
    let controller = sliver.controller();
    let second = controller.get_node_for(&"Second").unwrap();
    let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let now = Instant::now();
    let constraints = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame_at(constraints, now).unwrap();

    let tap = |rt: &mut Runtime, x, y, ms: u64| {
        for (delta, phase, buttons) in [
            (0, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (1, PointerPhase::Up, 0),
        ] {
            let event = RawPointerEvent::new(
                1,
                91,
                PointerDeviceKind::Mouse,
                buttons,
                Offset::new(x, y),
                phase,
                now + Duration::from_millis(ms + delta),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON));
            let _ = rt.handle_raw_pointer_event(event);
        }
    };
    tap(&mut runtime, 60., 60., 10);
    assert!(
        !controller.is_expanded(second),
        "tapping the label leaves the branch unchanged"
    );
    tap(&mut runtime, 23., 60., 20);
    assert!(
        controller.is_expanded(second),
        "the painted disclosure arrow is an actual pointer target"
    );
    runtime
        .run_frame_at(constraints, now + Duration::from_millis(32))
        .unwrap();
    tap(&mut runtime, 23., 60., 36);
    assert!(!controller.is_expanded(second));
}

#[test]
fn supplied_and_default_tree_controllers_are_inherited_by_row_builders() {
    use incular_widgets::{Builder, Directionality, SizedBox, TextDirection, TreeSliverController};
    use std::{cell::RefCell, rc::Rc};

    for supplied in [false, true] {
        let found = Rc::new(RefCell::new(None));
        let sliver = TreeSliver::new(stock_roots(), {
            let found = found.clone();
            move |_, _| {
                let found = found.clone();
                Builder::new(move |context| {
                    let controller = if supplied {
                        TreeSliverController::<&str>::of(context)
                    } else {
                        TreeSliverController::<&str>::maybe_of(context).expect("default controller")
                    };
                    found.borrow_mut().get_or_insert(controller);
                    SizedBox::new().into()
                })
            }
        });
        let expected = if supplied {
            TreeSliverController::new()
        } else {
            sliver.controller()
        };
        let sliver = if supplied {
            sliver.with_controller(expected.clone())
        } else {
            sliver
        };
        let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), Instant::now())
            .unwrap();
        assert!(found.borrow().as_ref().unwrap().same_controller(&expected));
    }
}

#[test]
fn switching_from_disclosure_to_whole_row_toggles_keeps_the_same_state_and_callback() {
    use incular_core::{Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::{
        Align, Alignment, Directionality, RawPointerEvent, SizedBox, Text, TextDirection,
        TreeSliverController,
    };
    use std::{cell::RefCell, rc::Rc};

    let roots = vec![
        TreeSliverNode::new("Root 0"),
        TreeSliverNode::new("Root 1")
            .with_children([
                TreeSliverNode::new("Child 1:0"),
                TreeSliverNode::new("Child 1:1"),
            ])
            .expanded(true),
        TreeSliverNode::new("Root 2").with_children([
            TreeSliverNode::new("Child 2:0"),
            TreeSliverNode::new("Child 2:1"),
        ]),
        TreeSliverNode::new("Root 3"),
    ];
    let expected = roots[1].id();
    let events = Rc::new(RefCell::new(Vec::new()));
    let controller = TreeSliverController::new();
    let sliver = TreeSliver::from_nodes(roots)
        .with_controller(controller.clone())
        .on_node_toggle({
            let events = events.clone();
            move |id| events.borrow_mut().push(id)
        });
    let view = |sliver: TreeSliver<&'static str>| -> Widget {
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]),
        )
        .into()
    };
    let mut runtime = Runtime::new(view(sliver.clone())).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    runtime.run_frame_at(constraints, now).unwrap();
    assert!(controller.is_expanded(expected));
    let tap = |rt: &mut Runtime, x, y, ms: u64| {
        for (delta, phase, buttons) in [
            (0, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (1, PointerPhase::Up, 0),
        ] {
            let event = RawPointerEvent::new(
                1,
                91,
                PointerDeviceKind::Mouse,
                buttons,
                Offset::new(x, y),
                phase,
                now + Duration::from_millis(ms + delta),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON));
            let _ = rt.handle_raw_pointer_event(event);
        }
    };

    tap(&mut runtime, 23., 60., 10);
    assert!(!controller.is_expanded(expected));
    assert_eq!(&*events.borrow(), &[expected]);
    runtime
        .run_frame_at(constraints, now + Duration::from_millis(180))
        .unwrap();
    assert!(!controller.is_expanded(expected));

    events.borrow_mut().clear();
    let root = runtime.tree().root().unwrap();
    let custom = sliver.with_row_builder(|node, _| {
        TreeSliver::<&str>::wrap_child_to_toggle_node(
            node.id(),
            SizedBox::new().width(180.).child(Align::new(
                Alignment::CENTER_LEFT,
                Text::new(*node.content()),
            )),
        )
    });
    runtime.schedule_update(root, view(custom)).unwrap();
    runtime
        .run_frame_at(constraints, now + Duration::from_millis(200))
        .unwrap();
    assert!(!controller.is_expanded(expected));
    tap(&mut runtime, 16., 60., 210);
    assert!(controller.is_expanded(expected));
    assert_eq!(&*events.borrow(), &[expected]);
}

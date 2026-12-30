use incular_config::{Axis, Clip, Constraints, TextDirection};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Column, Expanded, Flex, Flexible, Placeholder, Row, SizedBox, Widget,
    internal::{Key, RenderKind},
};

const HOST: Size = Size {
    width: 800.,
    height: 600.,
};
const ROW: Key = Key::Value(63_000);
const CHILD: Key = Key::Value(63_001);

fn render_bounds(runtime: &Runtime, key: &Key) -> incular_core::Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

#[test]
fn default_flexible_is_loose_for_the_actual_child() {
    let child = Widget::from(SizedBox::new().width(100.).height(200.)).with_key(CHILD);
    let row = Row::new([Flexible::new(child)]).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(row.into()).unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    assert_eq!(render_bounds(&runtime, &CHILD).size, Size::new(100., 200.));
}

fn zero_area_flex(expanded: bool) {
    let content = Placeholder::default();
    let child = if expanded {
        Widget::from(Expanded::new(content))
    } else {
        Widget::from(Flexible::new(content))
    };
    let row = Widget::from(Row::new([child.with_key(CHILD)]).text_direction(TextDirection::Ltr))
        .with_key(ROW);
    let mut runtime = Runtime::new(Center::new(row).into()).unwrap();
    runtime.run_frame(Constraints::tight(Size::ZERO)).unwrap();
    assert_eq!(render_bounds(&runtime, &ROW).size, Size::ZERO);
    assert_eq!(render_bounds(&runtime, &CHILD).size, Size::ZERO);
    assert!(
        runtime
            .tree_mut()
            .take_flex_overflow_diagnostics()
            .is_empty()
    );
}

#[test]
fn loose_flexible_has_zero_size_at_zero_view_area() {
    zero_area_flex(false);
}

#[test]
fn tight_expanded_has_zero_size_at_zero_view_area() {
    zero_area_flex(true);
}

#[test]
fn six_expanded_shares_at_400_and_199_do_not_trigger_fractional_overflow() {
    let scene = |height| {
        let column = Column::new(
            (0u64..6).map(|i| Expanded::new(Widget::from(SizedBox::new()).with_key(Key::Value(i)))),
        )
        .clip_behavior(Clip::HardEdge);
        let column = Widget::from(column).with_key(ROW);
        Widget::from(Center::new(SizedBox::new().height(height).child(column)))
    };
    let mut runtime = Runtime::new(scene(400.)).unwrap();
    let root = runtime.tree().root().unwrap();
    for height in [400., 199.] {
        runtime.schedule_update(root, scene(height)).unwrap();
        let paint = runtime.run_frame(Constraints::tight(HOST)).unwrap().0;
        let column = render_bounds(&runtime, &ROW);
        assert_eq!(column.size.height, height);
        for index in 0u64..6 {
            let child = render_bounds(&runtime, &Key::Value(index));
            assert!((child.size.height - height / 6.).abs() < 0.0001);
            assert!((child.origin.y - column.origin.y - height * index as f32 / 6.).abs() < 0.0001);
        }
        assert!(
            runtime
                .tree_mut()
                .take_flex_overflow_diagnostics()
                .is_empty()
        );
        assert!(!paint.expanded().commands().iter().any(|command| matches!(
            command,
            PaintCommand::PushClip { .. } | PaintCommand::PushClipRRect { .. }
        )));
    }
}

#[test]
fn clip_behavior_updates_the_same_empty_flex_render_object() {
    let scene = |clip| {
        let flex = Flex::new(Axis::Vertical, std::iter::empty::<Widget>());
        match clip {
            None => flex.into(),
            Some(mode) => flex.clip_behavior(mode).into(),
        }
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    let render = runtime.tree().render_id(root).unwrap();
    assert!(matches!(
        runtime.tree().render_object_kind(render),
        Some(RenderKind::Flex {
            clip_behavior: Clip::None,
            ..
        })
    ));
    runtime
        .schedule_update(root, scene(Some(Clip::AntiAlias)))
        .unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    assert_eq!(runtime.tree().render_id(root), Some(render));
    assert!(matches!(
        runtime.tree().render_object_kind(render),
        Some(RenderKind::Flex {
            clip_behavior: Clip::AntiAlias,
            ..
        })
    ));
}

#[test]
fn touch_taps_text_inside_a_flex_positioned_in_a_stack() {
    use incular_core::{Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::{
        ColoredBox, Directionality, GestureDetector, Positioned, RawPointerEvent, Stack, Text,
    };
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };

    let tapped = Rc::new(Cell::new(false));
    let seen = tapped.clone();
    let text = Widget::from(Text::new("X")).with_key(CHILD);
    let boxed = SizedBox::square(100.).child(ColoredBox::new(
        Color::rgba(0, 0, 255, 255),
        Center::new(text),
    ));
    let gesture = GestureDetector::new(boxed).on_tap(move || seen.set(true));
    let child = Positioned::new(Column::new([gesture])).left(10.).top(10.);
    let scene = Directionality::new(
        TextDirection::Ltr,
        ColoredBox::new(Color::rgba(0, 255, 0, 255), Stack::new([child])),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let time = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(HOST), time)
        .unwrap();
    let bounds = render_bounds(&runtime, &CHILD);
    let point = bounds.origin + Offset::new(bounds.size.width * 0.5, bounds.size.height * 0.5);
    assert!((point.x - 60.).abs() < 0.001 && (point.y - 60.).abs() < 0.001);
    assert!(!tapped.get());
    for (ms, phase, buttons) in [
        (1, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (2, PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            point,
            phase,
            time + Duration::from_millis(ms),
        ));
    }
    assert!(tapped.get());
}

#[test]
fn default_flex_spacing_is_zero_in_the_live_render() {
    let flex = Flex::new(Axis::Vertical, std::iter::empty::<Widget>());
    assert_eq!(flex.spacing, 0.);
    let mut runtime = Runtime::new(flex.into()).unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let Some(RenderKind::Flex { flex, .. }) =
        tree.render_object_kind(tree.render_id(root).unwrap())
    else {
        panic!("mounted Flex has no render spec");
    };
    assert_eq!(flex.spacing, 0.);
}

#[test]
fn retained_spacing_update_changes_height_and_child_positions_once() {
    use incular_config::MainAxisSize;
    use incular_core::Color;

    let scene = |spacing| {
        let children = [
            Color::rgba(255, 0, 0, 255),
            Color::rgba(0, 0, 255, 255),
            Color::rgba(0, 255, 0, 255),
        ]
        .into_iter()
        .enumerate()
        .map(|(slot, color)| {
            Widget::box_(Size::new(100., 100.), color).with_key(Key::Value(slot as u64))
        });
        let flex = Flex::new(Axis::Vertical, children)
            .text_direction(TextDirection::Ltr)
            .main_axis_size(MainAxisSize::Min)
            .spacing(spacing);
        Widget::from(Center::new(Widget::from(flex).with_key(ROW)))
    };
    let mut runtime = Runtime::new(scene(8.)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut first_render = None;
    for (spacing, height) in [(8., 316.), (18., 336.)] {
        runtime.schedule_update(root, scene(spacing)).unwrap();
        runtime.run_frame(Constraints::tight(HOST)).unwrap();
        let tree = runtime.tree();
        let element = tree.element_with_key(&ROW).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(render, *first_render.get_or_insert(render));
        let Some(RenderKind::Flex { flex, .. }) = tree.render_object_kind(render) else {
            panic!("mounted Flex has no render spec");
        };
        assert_eq!(flex.spacing, spacing);
        let whole = render_bounds(&runtime, &ROW);
        assert_eq!(whole.size, Size::new(100., height));
        for i in 0u64..3 {
            let child = render_bounds(&runtime, &Key::Value(i));
            assert_eq!(child.origin.y - whole.origin.y, i as f32 * (100. + spacing));
        }
    }
}

#[test]
fn nonflex_placeholder_in_a_zero_area_view_has_no_overflow_diagnostic() {
    let flex =
        Flex::new(Axis::Horizontal, [Placeholder::default()]).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(Center::new(Widget::from(flex).with_key(ROW)).into()).unwrap();
    let element = runtime.tree().element_with_key(&ROW).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    for (view_size, should_draw) in [(Size::ZERO, false), (HOST, true), (Size::ZERO, false)] {
        let frame = runtime.run_frame(Constraints::tight(view_size)).unwrap().0;
        assert_eq!(runtime.tree().render_id(element), Some(render));
        if !should_draw {
            assert_eq!(render_bounds(&runtime, &ROW).size, Size::ZERO);
        }
        assert!(
            runtime
                .tree_mut()
                .take_flex_overflow_diagnostics()
                .is_empty()
        );
        assert_eq!(
            frame.expanded().commands().iter().any(|paint| matches!(
                paint,
                PaintCommand::Border { .. } | PaintCommand::StrokePath { .. }
            )),
            should_draw,
        );
    }
}

#[test]
fn empty_flex_row_and_column_can_be_const_constructed() {
    const FLEX: Flex = Flex::empty(Axis::Vertical);
    const ROW: Row = Row::empty();
    const COLUMN: Column = Column::empty();
    assert_eq!(FLEX, Flex::builder().direction(Axis::Vertical).build());
    assert_eq!(ROW, Row::builder().build());
    assert_eq!(COLUMN, Column::builder().build());
    let rows: [Widget; 3] = [
        FLEX.into(),
        ROW.text_direction(TextDirection::Ltr).into(),
        COLUMN.into(),
    ];
    for scene in rows {
        let mut runtime = Runtime::new(scene).unwrap();
        runtime.run_frame(Constraints::tight(HOST)).unwrap();
        assert!(
            runtime
                .tree_mut()
                .take_flex_overflow_diagnostics()
                .is_empty()
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn nested_unbounded_flex_reports_the_child_and_a_recovery_path() {
    use incular_widgets::internal::TreeError;
    let scene = |expand| {
        let child = if expand {
            Column::new([Expanded::new(SizedBox::shrink())])
        } else {
            Column::empty()
        };
        let child = Widget::from(child).with_key(CHILD);
        Widget::from(Column::new([child]))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    let element = runtime.tree().element_with_key(&CHILD).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    let error = match runtime.run_frame(Constraints::tight(HOST)) {
        Ok(_) => panic!("an unbounded tight child cannot be laid out"),
        Err(error) => error,
    };
    let error = error.into_cause();
    assert!(matches!(error,
        TreeError::UnboundedFlex { dimension: "height", child_index: 0, render: invalid }
        if invalid == render
    ));
    let message = error.to_string();
    assert!(message.contains("first affected child: 0"));
    assert!(message.contains("\nSee also: Constrain the flex to a finite height"));
    assert!(message.contains("MainAxisSize::Min") && message.contains("FlexFit::Loose"));
    runtime.schedule_update(root, scene(false)).unwrap();
    runtime.run_frame(Constraints::tight(HOST)).unwrap();
    assert_eq!(runtime.tree().render_id(element), Some(render));
}

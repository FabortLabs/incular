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
        assert!(!paint.commands().iter().any(|command| matches!(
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

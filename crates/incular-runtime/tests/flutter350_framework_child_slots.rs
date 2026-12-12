//! Flutter 3.50.0 framework_test.dart multi-child render-element regressions.

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Column, Container, GlobalKey, SizedBox, Widget, internal::Key};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn a_column_exposes_all_five_mixed_key_slots_in_source_order() {
    let column: Key = GlobalKey::new().into();
    let one: Key = GlobalKey::new().into();
    let three: Key = GlobalKey::new().into();
    let children = [None, Some(one.clone()), None, Some(three.clone()), None].map(|key| {
        let child: Widget = Container::new().into();
        match key {
            Some(key) => child.with_key(key),
            None => child,
        }
    });
    let mut runtime =
        Runtime::new(Widget::from(Column::new(children)).with_key(column.clone())).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let parent = tree.element_with_key(&column).unwrap();
    let ids = tree.children(parent).unwrap();
    assert_eq!(ids.len(), 5);
    let one = tree.element_with_key(&one).unwrap();
    let three = tree.element_with_key(&three).unwrap();
    let observed = ids
        .iter()
        .map(|&id| {
            assert_eq!(tree.parent(id), Some(parent));
            assert!(tree.render_id(id).is_some());
            if id == one {
                Some(1)
            } else if id == three {
                Some(3)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(observed, [None, Some(1), None, Some(3), None]);
}

#[test]
fn a_column_keeps_the_keyed_render_when_its_middle_child_moves_under_the_last() {
    let key: Key = GlobalKey::new().into();
    let child = || Widget::from(SizedBox::new()).with_key(key.clone());
    let build = |nested| {
        let empty = || Widget::from(SizedBox::new());
        let children = if nested {
            [empty(), empty(), SizedBox::new().child(child()).into()]
        } else {
            [empty(), child(), empty()]
        };
        Widget::from(Column::new(children))
    };
    let mut runtime = Runtime::new(build(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let old = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(old).unwrap();
    assert_eq!(runtime.tree().children(root).unwrap()[1], old);

    runtime.schedule_update(root, build(true)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let ids = tree.children(root).unwrap();
    assert_eq!(ids.len(), 3);
    assert!(!ids.contains(&old));
    assert_eq!(tree.children(ids[2]).unwrap(), [old]);
    assert_eq!(tree.parent(old), Some(ids[2]));
    assert_eq!(tree.element_with_key(&key), Some(old));
    assert_eq!(tree.render_id(old), Some(render));

    runtime.schedule_update(root, build(false)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    assert_eq!(tree.children(root).unwrap()[1], old);
    assert_eq!(tree.parent(old), Some(root));
    assert_eq!(tree.render_id(old), Some(render));
}

#[test]
fn sizing_and_removing_the_child_preserve_the_sized_box_slot() {
    use incular_core::Color;
    use incular_widgets::Center;

    let wrapper: Key = GlobalKey::new().into();
    let child: Key = GlobalKey::new().into();
    let make = |size, has_child| {
        let mut box_ = SizedBox::from_size(size);
        if has_child {
            let paint = Widget::box_(Size::new(13., 17.), Color::WHITE).with_key(child.clone());
            box_ = box_.child(paint);
        }
        Widget::from(Center::new(Widget::from(box_).with_key(wrapper.clone())))
    };
    let mut runtime = Runtime::new(make(None, true)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let slot = tree.element_with_key(&wrapper).unwrap();
    let slot_render = tree.render_id(slot).unwrap();
    let paint = tree.element_with_key(&child).unwrap();
    assert_eq!(tree.parent(paint), Some(slot));
    for (size, has_child, expected) in [
        (None, true, Size::new(13., 17.)),
        (Some(Size::new(30., 40.)), true, Size::new(30., 40.)),
        (None, true, Size::new(13., 17.)),
        (None, false, Size::ZERO),
        (Some(Size::new(30., 40.)), false, Size::new(30., 40.)),
    ] {
        runtime
            .schedule_update(root, make(size, has_child))
            .unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        assert_eq!(tree.element_with_key(&wrapper), Some(slot));
        assert_eq!(tree.render_id(slot), Some(slot_render));
        assert_eq!(tree.element_layout_size(slot), Some(expected));
        if has_child {
            assert_eq!(tree.element_with_key(&child), Some(paint));
            assert_eq!(tree.element_layout_size(paint), Some(expected));
        } else {
            assert!(tree.children(slot).unwrap().is_empty());
            assert!(!tree.element_exists(paint));
        }
    }
}

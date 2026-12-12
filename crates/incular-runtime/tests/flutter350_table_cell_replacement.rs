use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, SizedBox, StateSetter, StatefulBuilder, Table, Text, TextDirection, Widget,
    internal::Key,
};

const HOST: Size = Size {
    width: 800.,
    height: 600.,
};

fn stateful_replace(columns: usize, count: usize, repump_parent: bool) {
    let slots: Vec<_> = (0..count)
        .map(|index| {
            let state = Rc::new(Cell::new(false));
            let handle = Rc::new(RefCell::new(None::<StateSetter>));
            let leaf = Key::Value(100 + index as u64);
            let builder = StatefulBuilder::new({
                let (state, handle, leaf) = (state.clone(), handle.clone(), leaf.clone());
                move |_, setter| {
                    handle.borrow_mut().get_or_insert(setter);
                    let value = if state.get() {
                        Widget::from(Text::new("CRASHHH"))
                    } else {
                        SizedBox::shrink().into()
                    };
                    value.with_key(leaf.clone())
                }
            });
            (
                state,
                handle,
                leaf,
                Widget::from(builder).with_key(Key::Value(index as u64)),
            )
        })
        .collect();
    let scene = || {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Table::new(columns, slots.iter().map(|slot| slot.3.clone())),
        ))
    };
    let mut runtime = Runtime::new(scene()).unwrap();
    let frame = Constraints::tight(HOST);
    let (before, _) = runtime.run_frame(frame).unwrap();
    assert!(
        !before
            .expanded()
            .commands()
            .iter()
            .any(|c| matches!(c, PaintCommand::GlyphRun { .. }))
    );
    let live = |runtime: &Runtime| {
        slots
            .iter()
            .map(|slot| runtime.tree().element_with_key(&slot.2).unwrap())
            .collect::<Vec<_>>()
    };
    let originals = live(&runtime);
    let old_last = *originals.last().unwrap();
    let first_render = runtime.tree().render_id(old_last).unwrap();
    let old_kind = std::mem::discriminant(runtime.tree().render_object_kind(first_render).unwrap());
    let (state, handle, _, _) = slots.last().unwrap();
    assert!(
        handle
            .borrow()
            .as_ref()
            .unwrap()
            .set_state(|| state.set(true))
    );
    if repump_parent {
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene()).unwrap();
    }
    let (after, _) = runtime.run_frame(frame).unwrap();
    assert!(
        after
            .expanded()
            .commands()
            .iter()
            .any(|c| matches!(c, PaintCommand::GlyphRun { .. }))
    );
    let replacements = live(&runtime);
    assert_eq!(replacements[..count - 1], originals[..count - 1]);
    let last = *replacements.last().unwrap();
    assert_ne!(old_last, last);
    assert!(!runtime.tree().element_exists(old_last));
    let new_render = runtime.tree().render_id(last).unwrap();
    assert_ne!(new_render, first_render);
    assert_ne!(
        std::mem::discriminant(runtime.tree().render_object_kind(new_render).unwrap()),
        old_kind
    );
    let labels = runtime
        .tree()
        .semantics()
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some("CRASHHH"))
        .count();
    assert_eq!(labels, 1);
}

#[test]
fn a_single_stateful_cell_replaces_its_actual_render_kind_during_parent_repump() {
    stateful_replace(1, 1, true);
}

#[test]
fn the_last_of_six_cells_can_change_render_kind_without_replacing_its_neighbors() {
    stateful_replace(3, 6, false);
}

#[test]
fn a_replaced_cell_never_needs_to_have_run_its_first_layout() {
    let scene = |key| {
        Table::new(
            1,
            [
                Widget::from(Text::new("Hello").text_direction(TextDirection::Ltr))
                    .with_key(Key::Value(key)),
            ],
        )
        .text_direction(TextDirection::Ltr)
        .into()
    };
    let mut runtime = Runtime::new(scene(1)).unwrap();
    let root = runtime.tree().root().unwrap();
    // Use the actual mounted child; the key index is not built yet.
    let previous = runtime.tree().children(root).unwrap()[0];
    let render = runtime.tree().render_id(previous).unwrap();
    assert_eq!(runtime.tree().render_needs_layout(render), Some(true));
    runtime.schedule_update(root, scene(2)).unwrap();
    let (frame, _) = runtime.run_frame(Constraints::tight(HOST)).unwrap();
    assert!(!runtime.tree().element_exists(previous));
    assert!(runtime.tree().element_with_key(&Key::Value(1)).is_none());
    assert!(runtime.tree().element_with_key(&Key::Value(2)).is_some());
    assert!(
        frame
            .expanded()
            .commands()
            .iter()
            .any(|c| matches!(c, PaintCommand::GlyphRun { .. }))
    );
    assert_eq!(
        runtime
            .tree()
            .semantics()
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some("Hello"))
            .count(),
        1
    );
}

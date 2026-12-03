use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayInsertError, OverlayInsertPosition};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, GestureDetector, LayoutBuilder, Semantics, SizedBox, Widget, internal::Key,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const COLORS: [Color; 3] = [
    Color::rgba(23, 43, 63, 255),
    Color::rgba(83, 103, 123, 255),
    Color::rgba(143, 163, 183, 255),
];
const NAMES: [&str; 3] = ["lower", "middle", "upper"];

fn frame(runtime: &mut Runtime) -> Vec<(Color, Rect)> {
    let (list, _) = runtime.run_frame(Constraints::tight(SIZE)).unwrap();
    runtime.tree().verify_invariants().unwrap();
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color, .. } if COLORS.contains(color) => {
                Some((*color, *rect))
            }
            _ => None,
        })
        .collect()
}

#[cfg(debug_assertions)]
#[test]
fn overlay_entry_allocation_has_one_create_and_one_explicit_dispose() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use incular_navigation::OverlayEntryLifecycleError;

    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "OverlayEntry" {
                events.borrow_mut().push(event);
            }
        }
    });
    let entry = OverlayEntry::from_builder(|_| SizedBox::expand().into());
    let clone = entry.clone();
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].kind, ObjectEventKind::Created);
    entry.try_dispose().unwrap();
    assert_eq!(
        clone.try_dispose(),
        Err(OverlayEntryLifecycleError::AlreadyDisposed)
    );
    assert_eq!(
        events.borrow().len(),
        2,
        "explicit disposal is observable while a clone survives"
    );
    drop(entry);
    drop(clone);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].id, events[1].id);
    assert_eq!(events[1].library, "widgets");
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
}

#[test]
fn each_onstage_entry_builder_sees_its_actual_overlay_and_fills_the_surface() {
    let overlay = Overlay::new();
    let first_id = Rc::new(Cell::new(None));
    let owners = Rc::new(RefCell::new(Vec::new()));
    let layouts = Rc::new(RefCell::new(Vec::new()));
    for (name, color) in NAMES[..2].iter().zip(&COLORS[..2]) {
        let name = *name;
        let color = *color;
        let overlay_owner = OverlayEntry::from_builder({
            let owners = owners.clone();
            let layouts = layouts.clone();
            move |context| {
                let owner = Overlay::of(context)
                    .ok()
                    .expect("the mounted builder has an Overlay");
                owners.borrow_mut().push((
                    name,
                    owner.entries()[0].id(),
                    Directionality::of(context),
                ));
                let layouts = layouts.clone();
                LayoutBuilder::new(move |_, constraints| {
                    layouts.borrow_mut().push((name, constraints));
                    Widget::box_(SIZE, color).with_key(name)
                })
                .into()
            }
        });
        let id = overlay.insert(overlay_owner);
        if first_id.get().is_none() {
            first_id.set(Some(id));
        }
    }
    let surface = overlay.host().with_key("overlay");
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, surface).into()).unwrap();
    let paint = frame(&mut runtime);
    assert_eq!(
        *owners.borrow(),
        [
            ("lower", first_id.get().unwrap(), TextDirection::Ltr),
            ("middle", first_id.get().unwrap(), TextDirection::Ltr),
        ]
    );
    assert_eq!(
        *layouts.borrow(),
        [
            ("lower", Constraints::tight(SIZE)),
            ("middle", Constraints::tight(SIZE))
        ]
    );
    let full = Rect::from_origin_size(Offset::new(0., 0.), SIZE);
    assert_eq!(paint, [(COLORS[0], full), (COLORS[1], full)]);
    for name in ["overlay", "lower", "middle"] {
        let id = runtime.tree().element_with_key(&Key::from(name)).unwrap();
        assert_eq!(runtime.tree().element_bounds(id), Some(full));
        assert_eq!(runtime.tree().element_layout_size(id), Some(SIZE));
        let render = runtime.tree().render_id(id).unwrap();
        assert_eq!(runtime.tree().render_needs_layout(render), Some(false));
        assert_eq!(runtime.tree().render_needs_paint(render), Some(false));
    }
}

#[test]
fn an_opaque_entry_keeps_lower_retained_entries_mounted_but_out_of_layout_and_input() {
    let overlay = Overlay::new();
    let layout = Rc::new(RefCell::new(Vec::new()));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let mut entries = Vec::new();
    for (name, rgba) in NAMES.into_iter().zip(COLORS) {
        let content: Widget = LayoutBuilder::new({
            let layout = layout.clone();
            let hits = hits.clone();
            move |_, constraints| {
                assert_eq!(constraints, Constraints::tight(SIZE));
                layout.borrow_mut().push(name);
                let hits = hits.clone();
                GestureDetector::new(Semantics::new(Widget::box_(SIZE, rgba)).label(name))
                    .on_tap(move || hits.borrow_mut().push(name))
                    .into()
            }
        })
        .into();
        let entry = OverlayEntry::new(content.with_key(name));
        entry.set_opaque(true);
        entry.set_maintain_state(true);
        overlay.insert(entry.clone());
        entries.push(entry);
    }
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    let ids = frame(&mut runtime);
    assert_eq!(
        ids.iter().map(|(color, _)| *color).collect::<Vec<_>>(),
        [COLORS[2]]
    );
    assert_eq!(*layout.borrow(), ["upper"]);
    assert!(entries.iter().all(OverlayEntry::mounted));
    for name in ["lower", "middle"] {
        let tree = runtime.tree();
        let id = tree.element_with_key(&Key::from(name)).unwrap();
        let render = tree.render_id(id).unwrap();
        assert_eq!(tree.element_layout_size(id), None);
        assert_eq!(tree.render_needs_layout(render), Some(true));
        assert_eq!(tree.render_needs_paint(render), Some(true));
    }
    let tree = runtime.tree();
    let upper = tree.element_with_key(&Key::from("upper")).unwrap();
    let render = tree.render_id(upper).unwrap();
    assert_eq!(tree.element_layout_size(upper), Some(SIZE));
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(false));
    let parked = runtime
        .tree()
        .element_with_key(&Key::from("middle"))
        .unwrap();
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .all(|(_, node)| !matches!(node.label.as_deref(), Some("lower" | "middle")))
    );
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(20., 20.),
        });
    }
    assert_eq!(*hits.borrow(), ["upper"]);

    entries[2].try_remove().unwrap();
    let ids = frame(&mut runtime);
    assert_eq!(
        ids.iter().map(|(color, _)| *color).collect::<Vec<_>>(),
        [COLORS[1]]
    );
    assert_eq!(*layout.borrow(), ["upper", "middle"]);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("middle")),
        Some(parked)
    );
    assert!(!entries[2].mounted());
    let tree = runtime.tree();
    assert_eq!(tree.element_layout_size(parked), Some(SIZE));
    let render = tree.render_id(parked).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(false));
}

#[test]
fn invalid_overlay_anchors_leave_the_live_order_and_incoming_entry_untouched() {
    let overlay = Overlay::new();
    let base = OverlayEntry::new(Widget::box_(SIZE, COLORS[0]));
    overlay.insert(base.clone());
    let missing = OverlayEntry::new(SizedBox::shrink());
    let added = OverlayEntry::new(Widget::box_(SIZE, COLORS[1]));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    let first = frame(&mut runtime);
    for position in [
        OverlayInsertPosition::Above(missing.id()),
        OverlayInsertPosition::Below(missing.id()),
    ] {
        let error = overlay
            .try_insert_all(position, [added.clone()])
            .unwrap_err();
        assert_eq!(error, OverlayInsertError::MissingAnchor);
        assert_eq!(
            error.to_string(),
            "The supplied anchor is not present in the target Overlay."
        );
        assert_eq!(overlay.entries().len(), 1);
        assert!(!added.mounted());
        assert_eq!(frame(&mut runtime), first);
    }
    assert_eq!(
        overlay.try_insert_above(base.id(), added.clone()),
        Ok(Some(added.id()))
    );
    let second = frame(&mut runtime);
    assert_eq!(
        second.iter().map(|(color, _)| *color).collect::<Vec<_>>(),
        [COLORS[0], COLORS[1]]
    );
    for anchor in [missing.id(), added.id()] {
        assert_eq!(
            overlay.try_rearrange([base.clone()], OverlayInsertPosition::Above(anchor)),
            Err(OverlayInsertError::MissingAnchor)
        );
        assert!(base.mounted() && added.mounted());
        assert_eq!(frame(&mut runtime), second);
    }

    let lower = OverlayEntry::new(Widget::box_(SIZE, COLORS[2]));
    assert_eq!(
        overlay.try_insert_below(base.id(), lower.clone()),
        Ok(Some(lower.id()))
    );
    assert_eq!(
        frame(&mut runtime)
            .iter()
            .map(|(color, _)| *color)
            .collect::<Vec<_>>(),
        [COLORS[2], COLORS[0], COLORS[1]]
    );
}

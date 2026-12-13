use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayEntryId};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, GestureDetector, Positioned, SizedBox, Text, Widget, internal::Key,
};

const BASE: Color = Color::rgba(15, 35, 55, 255);
const NEW: Color = Color::rgba(65, 85, 105, 255);
const TOP: Color = Color::rgba(125, 145, 165, 255);

type Log = Rc<RefCell<Vec<&'static str>>>;

fn entry(name: &'static str, color: Color, builds: &Log, hits: &Log) -> OverlayEntry {
    let builds = builds.clone();
    let hits = hits.clone();
    OverlayEntry::from_builder(move |_| {
        builds.borrow_mut().push(name);
        let hits = hits.clone();
        Widget::from(
            GestureDetector::new(Widget::box_(Size::new(40., 40.), color))
                .on_tap(move || hits.borrow_mut().push(name)),
        )
        .with_key(name)
    })
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn describe(runtime: &mut Runtime) -> Vec<Color> {
    let (frame, _) = runtime.run_frame(bounds()).unwrap();
    runtime.tree().verify_invariants().unwrap();
    frame
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } if [BASE, NEW, TOP].contains(color) => Some(*color),
            _ => None,
        })
        .collect()
}

fn test_insertion(
    other_on_top: bool,
    insert: impl FnOnce(&Overlay, OverlayEntryId, OverlayEntry),
    expected_build: &[&str],
    colors: &[Color],
    hit: &str,
) {
    let overlay = Overlay::new();
    let builds: Log = Rc::default();
    let hits: Log = Rc::default();
    let base = overlay.insert(entry("Base", BASE, &builds, &hits));
    if other_on_top {
        overlay.insert(entry("Top", TOP, &builds, &hits));
    }
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    assert_eq!(
        describe(&mut runtime),
        if other_on_top {
            vec![BASE, TOP]
        } else {
            vec![BASE]
        },
    );
    let initial_builds = std::mem::take(&mut *builds.borrow_mut());
    if other_on_top {
        assert_eq!(initial_builds, ["Base", "Top"]);
    } else {
        assert_eq!(initial_builds, ["Base"]);
    }
    let base_key = Key::from("Base");
    let base_element = runtime.tree().element_with_key(&base_key).unwrap();

    insert(&overlay, base, entry("New", NEW, &builds, &hits));
    assert_eq!(describe(&mut runtime), colors);
    assert_eq!(*builds.borrow(), expected_build);
    assert_eq!(
        runtime.tree().element_with_key(&base_key),
        Some(base_element)
    );

    let point = runtime.tree().element_bounds(base_element).unwrap().origin + Offset::new(5., 5.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithId {
            pointer: 1,
            phase,
            position: point,
        });
    }
    assert_eq!(*hits.borrow(), [hit]);
}

#[test]
fn inserting_a_single_entry_on_top_builds_base_then_new_and_gives_new_the_hit() {
    test_insertion(
        false,
        |overlay, _, entry| {
            overlay.insert(entry);
        },
        &["Base", "New"],
        &[BASE, NEW],
        "New",
    );
}

#[test]
fn inserting_a_single_entry_below_builds_new_before_base_and_keeps_base_the_hit() {
    test_insertion(
        false,
        |overlay, base, entry| {
            overlay.try_insert_below(base, entry).unwrap();
        },
        &["New", "Base"],
        &[NEW, BASE],
        "Base",
    );
}

#[test]
fn inserting_above_an_entry_places_the_new_entry_between_base_and_top() {
    test_insertion(
        true,
        |overlay, base, entry| {
            overlay.try_insert_above(base, entry).unwrap();
        },
        &["Base", "New", "Top"],
        &[BASE, NEW, TOP],
        "Top",
    );
}

#[test]
fn a_positioned_overlay_child_uses_parent_data_without_an_extra_offset() {
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::from_builder(|_| {
        Positioned::new(Widget::from(Text::new("positioned child")).with_key("positioned child"))
            .left(145.)
            .top(123.)
            .into()
    }));
    let root = Directionality::new(TextDirection::Ltr, overlay.host());
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let positioned = runtime
        .tree()
        .element_with_key(&Key::from("positioned child"))
        .unwrap();
    let measured = runtime.tree().element_bounds(positioned).unwrap();
    assert_eq!(measured.origin, Offset::new(145., 123.));
    assert!(measured.size.width > 0. && measured.size.height > 0.);
}

#[test]
fn two_overlay_entries_mount_safely_in_a_zero_area_overlay() {
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(
        Widget::from(Text::new("X")).with_key("X"),
    ));
    overlay.insert(OverlayEntry::new(
        Widget::from(Text::new("Y")).with_key("Y"),
    ));
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::shrink().child(overlay.host().with_key("zero overlay"))),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    for _ in 0..2 {
        runtime.run_frame(bounds()).unwrap();
        let host = runtime
            .tree()
            .element_with_key(&Key::from("zero overlay"))
            .unwrap();
        assert_eq!(
            runtime.tree().element_bounds(host).unwrap().size,
            Size::new(0., 0.)
        );
        assert!(runtime.tree().element_with_key(&Key::from("X")).is_some());
        assert!(runtime.tree().element_with_key(&Key::from("Y")).is_some());
        runtime.tree().verify_invariants().unwrap();
    }
}

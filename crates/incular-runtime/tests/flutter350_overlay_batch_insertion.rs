//! Mounted paint and hit order after atomic manual overlay insertion.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayInsertError, OverlayInsertPosition};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{Builder, GestureDetector, Widget, internal::Key};

const BASE: Color = Color::rgba(20, 40, 60, 255);
const NEW1: Color = Color::rgba(70, 90, 110, 255);
const NEW2: Color = Color::rgba(120, 140, 160, 255);
const TOP: Color = Color::rgba(170, 190, 210, 255);
const INSERTED: Color = Color::rgba(220, 230, 240, 255);

fn entry(name: &'static str, color: Color, taps: &Rc<RefCell<Vec<&'static str>>>) -> OverlayEntry {
    let taps = taps.clone();
    let content: Widget = GestureDetector::new(Widget::box_(Size::new(40., 40.), color))
        .on_tap(move || taps.borrow_mut().push(name))
        .into();
    OverlayEntry::new(content.with_key(name))
}

fn building_entry(
    name: &'static str,
    color: Color,
    taps: &Rc<RefCell<Vec<&'static str>>>,
    builds: &Rc<RefCell<Vec<&'static str>>>,
) -> OverlayEntry {
    let taps = taps.clone();
    let builds = builds.clone();
    OverlayEntry::from_builder(move |_| {
        builds.borrow_mut().push(name);
        let taps = taps.clone();
        let content: Widget = GestureDetector::new(Widget::box_(Size::new(40., 40.), color))
            .on_tap(move || taps.borrow_mut().push(name))
            .into();
        content.with_key(name)
    })
}

fn frame(runtime: &mut Runtime) -> Vec<Color> {
    let (list, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. }
                if [BASE, NEW1, NEW2, TOP, INSERTED].contains(color) =>
            {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn mounted_batch_order_and_hits_follow_top_above_and_below() {
    for (mode, expected, expected_builds, top_name) in [
        (
            "top",
            vec![BASE, NEW1, NEW2],
            vec!["base", "new 1", "new 2"],
            "new 2",
        ),
        (
            "below",
            vec![NEW1, NEW2, BASE],
            vec!["new 1", "new 2", "base"],
            "base",
        ),
        (
            "above",
            vec![BASE, NEW1, NEW2, TOP],
            vec!["base", "new 1", "new 2", "top"],
            "top",
        ),
    ] {
        let overlay = Overlay::new();
        let taps = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::new(RefCell::new(Vec::new()));
        let base = overlay.insert(building_entry("base", BASE, &taps, &builds));
        if mode == "above" {
            overlay.insert(building_entry("top", TOP, &taps, &builds));
        }
        let mut runtime = Runtime::new(overlay.host()).unwrap();
        let old = frame(&mut runtime);
        assert_eq!(
            old,
            if mode == "above" {
                vec![BASE, TOP]
            } else {
                vec![BASE]
            }
        );
        assert_eq!(
            std::mem::take(&mut *builds.borrow_mut()),
            if mode == "above" {
                vec!["base", "top"]
            } else {
                vec!["base"]
            }
        );
        let base_key = Key::from("base");
        let original_base = runtime.tree().element_with_key(&base_key).unwrap();

        let position = match mode {
            "top" => OverlayInsertPosition::Top,
            "below" => OverlayInsertPosition::Below(base),
            "above" => OverlayInsertPosition::Above(base),
            _ => unreachable!(),
        };
        overlay
            .try_insert_all(
                position,
                [
                    building_entry("new 1", NEW1, &taps, &builds),
                    building_entry("new 2", NEW2, &taps, &builds),
                ],
            )
            .unwrap();
        assert_eq!(frame(&mut runtime), expected);
        assert_eq!(std::mem::take(&mut *builds.borrow_mut()), expected_builds);
        assert_eq!(
            runtime.tree().element_with_key(&base_key),
            Some(original_base)
        );

        let point =
            runtime.tree().element_bounds(original_base).unwrap().origin + Offset::new(5., 5.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: point,
            });
        }
        assert_eq!(&*taps.borrow(), &[top_name]);

        // A rejected group leaves both the current frame and the otherwise
        // detached first entry alone, even when the invalid item is last.
        let candidate = entry("candidate", NEW1, &taps);
        let already_visible = overlay.entries().last().cloned().unwrap();
        assert_eq!(
            overlay.try_insert_all(
                OverlayInsertPosition::Top,
                [candidate.clone(), already_visible]
            ),
            Err(OverlayInsertError::AlreadyInTarget),
        );
        assert_eq!(frame(&mut runtime), expected);
        assert!(builds.borrow().is_empty());
        assert_eq!(
            Overlay::new().try_insert(candidate.clone()),
            Ok(candidate.id())
        );
    }
}

#[test]
fn rearranging_retains_existing_paint_and_inserts_the_untouched_group_as_a_unit() {
    for (mode, expected, expected_builds, top_name) in [
        (
            "top",
            [TOP, INSERTED, NEW2, BASE, NEW1],
            ["three", "four", "two", "zero", "one"],
            "one",
        ),
        (
            "above",
            [TOP, INSERTED, NEW2, NEW1, BASE],
            ["three", "four", "two", "one", "zero"],
            "zero",
        ),
        (
            "below",
            [TOP, INSERTED, NEW1, NEW2, BASE],
            ["three", "four", "one", "two", "zero"],
            "zero",
        ),
    ] {
        let overlay = Overlay::new();
        let taps = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::new(RefCell::new(Vec::new()));
        let entries = [
            building_entry("zero", BASE, &taps, &builds),
            building_entry("one", NEW1, &taps, &builds),
            building_entry("two", NEW2, &taps, &builds),
            building_entry("three", TOP, &taps, &builds),
        ];
        overlay
            .try_insert_all(OverlayInsertPosition::Top, entries.clone())
            .unwrap();
        let mut runtime = Runtime::new(overlay.host()).unwrap();
        assert_eq!(frame(&mut runtime), [BASE, NEW1, NEW2, TOP]);
        assert_eq!(
            std::mem::take(&mut *builds.borrow_mut()),
            ["zero", "one", "two", "three"]
        );
        let names = ["zero", "one", "two", "three"].map(Key::from);
        let original = names
            .each_ref()
            .map(|key| runtime.tree().element_with_key(key).unwrap());
        let requested = [
            entries[3].clone(),
            building_entry("four", INSERTED, &taps, &builds),
            entries[2].clone(),
            entries[0].clone(),
        ];
        let position = match mode {
            "top" => OverlayInsertPosition::Top,
            "above" => OverlayInsertPosition::Above(entries[2].id()),
            "below" => OverlayInsertPosition::Below(entries[2].id()),
            _ => unreachable!(),
        };
        assert_eq!(overlay.try_rearrange(requested.clone(), position), Ok(true));
        assert_eq!(frame(&mut runtime), expected);
        assert_eq!(std::mem::take(&mut *builds.borrow_mut()), expected_builds);
        assert_eq!(
            names
                .each_ref()
                .map(|key| runtime.tree().element_with_key(key).unwrap()),
            original,
        );
        let point =
            runtime.tree().element_bounds(original[0]).unwrap().origin + Offset::new(5., 5.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: point,
            });
        }
        assert_eq!(&*taps.borrow(), &[top_name]);
        assert_eq!(overlay.try_rearrange(requested, position), Ok(false));
        assert_eq!(frame(&mut runtime), expected);
        assert!(builds.borrow().is_empty());
    }
}

#[test]
fn a_mounted_overlay_is_discoverable_inside_and_default_clips_even_without_overflow() {
    use incular_core::Rect;
    use incular_widgets::Positioned;
    use std::cell::Cell;

    let overlay = Overlay::new();
    let seen = Rc::new(Cell::new(None));
    let observer = Builder::new({
        let seen = seen.clone();
        move |context| {
            seen.set(
                Overlay::maybe_of(context)
                    .and_then(|owner| owner.entries().first().map(OverlayEntry::id)),
            );
            Widget::box_(Size::new(20., 20.), BASE).with_key("visible entry")
        }
    });
    let entry = overlay.insert(OverlayEntry::new(
        Positioned::new(observer.clone())
            .left(10.)
            .top(0.)
            .width(20.)
            .height(20.),
    ));
    let scene = |mounted| {
        let overlay = overlay.clone();
        let observer = observer.clone();
        Builder::new(move |_| {
            if mounted {
                overlay.host()
            } else {
                observer.clone().into()
            }
        })
        .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let list = runtime.run_frame(constraints).unwrap().0;
    assert_eq!(seen.get(), Some(entry));
    let child = runtime
        .tree()
        .element_with_key(&Key::from("visible entry"))
        .unwrap();
    assert_eq!(
        runtime.tree().element_bounds(child).unwrap(),
        Rect::from_origin_size(Offset::new(10., 0.), Size::new(20., 20.)),
    );
    let viewport = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    let list = list.expanded();
    let commands = list.commands();
    let clip = commands
        .iter()
        .position(|cmd| matches!(cmd, PaintCommand::PushClip { rect } if *rect == viewport))
        .unwrap();
    let fill = commands
        .iter()
        .position(|cmd| matches!(cmd, PaintCommand::Rect { color, .. } if *color == BASE))
        .unwrap();
    assert!(clip < fill);
    assert!(
        commands[fill + 1..]
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::PopClip))
    );

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(false))
        .unwrap();
    runtime.run_frame(constraints).unwrap();
    assert_eq!(seen.get(), None);
}

#[test]
fn a_retained_overlay_host_updates_all_clip_modes_and_its_approximate_clip() {
    use incular_core::Rect;
    use incular_rendering::ClipCoverage;
    use incular_widgets::{Clip, Positioned, internal::RenderKind};

    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(
        Positioned::new(Widget::box_(Size::new(40., 40.), BASE).with_key("clip child"))
            .left(10.)
            .top(10.)
            .width(40.)
            .height(40.),
    ));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let hull = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    runtime.run_frame(constraints).unwrap();
    let root = runtime.tree().root().unwrap();
    let key = Key::from("clip child");
    let entry = runtime.tree().element_with_key(&key).unwrap();
    // Locate the actual clipping ancestor rather than prescribing the
    // number of non-rendering scope/lifecycle wrappers in the host.
    let (clip_node, clip_render) = {
        let tree = runtime.tree();
        let mut candidate = tree.parent(entry);
        loop {
            let node = candidate.expect("the mounted entry has a clipping ancestor");
            if let Some(render) = tree.render_id(node)
                && matches!(
                    tree.render_object_kind(render),
                    Some(RenderKind::ClipRect { .. })
                )
            {
                break (node, render);
            }
            candidate = tree.parent(node);
        }
    };
    assert!(matches!(
        runtime.tree().render_object_kind(clip_render),
        Some(RenderKind::ClipRect {
            clip_behavior: Clip::HardEdge,
            ..
        })
    ));
    for (clip, coverage) in [
        (Clip::None, None),
        (Clip::HardEdge, Some(ClipCoverage::HardEdge)),
        (Clip::AntiAlias, Some(ClipCoverage::AntiAlias)),
        (
            Clip::AntiAliasWithSaveLayer,
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
    ] {
        runtime
            .schedule_update(root, overlay.host_with_clip(clip))
            .unwrap();
        let list = runtime.run_frame(constraints).unwrap().0;
        assert_eq!(runtime.tree().render_id(clip_node), Some(clip_render));
        assert_eq!(runtime.tree().element_with_key(&key), Some(entry));
        assert!(matches!(runtime.tree().render_object_kind(clip_render),
            Some(RenderKind::ClipRect { clip_behavior, .. }) if *clip_behavior == clip));
        assert_eq!(
            runtime.tree().describe_approximate_paint_clip(clip_render),
            coverage.map(|_| hull)
        );
        let actual = list
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } => Some((rrect.rect, *coverage)),
                _ => None,
            });
        assert_eq!(actual, coverage.map(|mode| (hull, mode)));
    }
}

#[test]
fn an_entry_marked_opaque_while_detached_unmounts_covered_nonretained_entries() {
    use incular_widgets::Positioned;

    let overlay = Overlay::new();
    let taps = Rc::new(RefCell::new(Vec::new()));
    overlay.insert(entry("base", BASE, &taps));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    assert_eq!(frame(&mut runtime), [BASE]);
    let base_key = Key::from("base");
    let original = runtime.tree().element_with_key(&base_key).unwrap();
    let top = OverlayEntry::new(
        Positioned::new(entry("opaque top", NEW1, &taps).child)
            .left(10.)
            .top(10.)
            .width(40.)
            .height(40.),
    );
    assert!(!top.is_opaque());
    top.set_opaque(true);
    assert!(top.is_opaque());
    assert_eq!(
        frame(&mut runtime),
        [BASE],
        "detached setter did not mutate the host"
    );
    overlay.insert(top.clone());
    assert_eq!(frame(&mut runtime), [NEW1]);
    assert!(runtime.tree().element_with_key(&base_key).is_none());
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("opaque top"))
            .is_some()
    );

    let press = |runtime: &mut Runtime, point: Offset| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: point,
            });
        }
    };
    press(&mut runtime, Offset::new(75., 75.));
    assert!(
        taps.borrow().is_empty(),
        "no tap reaches content below the opaque entry"
    );
    press(&mut runtime, Offset::new(20., 20.));
    assert_eq!(&*taps.borrow(), &["opaque top"]);

    // Clones share the attached flag. Revealing a non-retained previous
    // entry creates a new mount under the same descriptor.
    top.set_opaque(false);
    assert!(!overlay.entries().last().unwrap().is_opaque());
    assert_eq!(frame(&mut runtime), [BASE, NEW1]);
    assert_ne!(
        runtime.tree().element_with_key(&base_key).unwrap(),
        original
    );
    press(&mut runtime, Offset::new(75., 75.));
    assert_eq!(&*taps.borrow(), &["opaque top", "base"]);
}

#[test]
fn an_opaque_entry_keeps_requested_state_but_excludes_its_taps_and_semantics() {
    use incular_widgets::{Directionality, Positioned, Text, TextDirection};

    let overlay = Overlay::new();
    let taps = Rc::new(RefCell::new(Vec::new()));
    let bottom: Widget = GestureDetector::new(Text::new("bottom"))
        .on_tap({
            let taps = taps.clone();
            move || taps.borrow_mut().push("bottom")
        })
        .into();
    let bottom = OverlayEntry::new(bottom.with_key("retained bottom"));
    bottom.set_maintain_state(true);
    overlay.insert(bottom.clone());
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap();
    frame(&mut runtime);
    let bottom_key = Key::from("retained bottom");
    let mounted_bottom = runtime.tree().element_with_key(&bottom_key).unwrap();
    let semantic = |runtime: &Runtime, label| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    assert!(semantic(&runtime, "bottom"));

    let top: Widget = GestureDetector::new(Text::new("top"))
        .on_tap({
            let taps = taps.clone();
            move || taps.borrow_mut().push("top")
        })
        .into();
    let top = OverlayEntry::new(
        Positioned::new(top)
            .left(100.)
            .top(100.)
            .width(100.)
            .height(40.),
    );
    let press = |runtime: &mut Runtime, point| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: point,
            });
        }
    };
    press(&mut runtime, Offset::new(5., 5.));
    assert_eq!(&*taps.borrow(), &["bottom"]);

    top.set_opaque(true);
    overlay.insert(top.clone());
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&bottom_key),
        Some(mounted_bottom)
    );
    assert!(!semantic(&runtime, "bottom"));
    assert!(semantic(&runtime, "top"));
    press(&mut runtime, Offset::new(5., 5.));
    assert_eq!(&*taps.borrow(), &["bottom"]);
    press(&mut runtime, Offset::new(105., 105.));
    assert_eq!(&*taps.borrow(), &["bottom", "top"]);

    overlay.remove(top.id()).unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&bottom_key),
        Some(mounted_bottom)
    );
    assert!(semantic(&runtime, "bottom"));
    press(&mut runtime, Offset::new(5., 5.));
    assert_eq!(&*taps.borrow(), &["bottom", "top", "bottom"]);

    // The original semantics case starts covered, without a warm cache.
    overlay.insert(top);
    let mut fresh =
        Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap();
    frame(&mut fresh);
    assert!(fresh.tree().element_with_key(&bottom_key).is_some());
    assert!(!semantic(&fresh, "bottom"));
    assert!(semantic(&fresh, "top"));
}

#[test]
fn a_hidden_layout_builder_uses_only_constraints_it_has_actually_seen() {
    use incular_widgets::{
        CustomSingleChildLayout, LayoutBuilder, SingleChildLayoutDelegate, SizedBox,
    };
    use std::cell::Cell;

    struct Measure(Rc<Cell<usize>>);
    impl SingleChildLayoutDelegate for Measure {
        fn get_size(&self, constraints: Constraints) -> Size {
            self.0.set(self.0.get() + 1);
            constraints.biggest()
        }
        fn should_relayout(&self, _previous: &Self) -> bool {
            true
        }
    }

    #[derive(Clone, Copy)]
    struct Version(u32);
    let overlay = Overlay::new();
    let observations = Rc::new(RefCell::new(Vec::new()));
    let measured = Rc::new(Cell::new(0));
    let builder_key = Key::from("covered layout builder");
    let make_builder = || {
        let observations = observations.clone();
        let measured = measured.clone();
        Widget::from(LayoutBuilder::new(move |context, incoming| {
            let value = context.depend_on::<Version>().unwrap().0;
            observations.borrow_mut().push((value, incoming));
            CustomSingleChildLayout::new(Measure(measured.clone()), SizedBox::square(10.)).into()
        }))
        .with_key(builder_key.clone())
    };
    let bottom = OverlayEntry::new(make_builder());
    bottom.set_maintain_state(true);
    overlay.insert(bottom);
    let top = OverlayEntry::new(Widget::box_(Size::new(10., 10.), TOP));
    top.set_opaque(true);
    overlay.insert(top.clone());
    let scene = |version| Widget::environment_scope(Version(version), overlay.host());
    let mut runtime = Runtime::new(scene(1)).unwrap();
    assert_eq!(frame(&mut runtime), [TOP]);
    assert!(
        observations.borrow().is_empty(),
        "no builder before its first layout"
    );
    let builder = runtime.tree().element_with_key(&builder_key).unwrap();
    runtime.schedule_update(builder, make_builder()).unwrap();
    frame(&mut runtime);
    assert!(
        observations.borrow().is_empty(),
        "an explicit dirty build is deferred until first layout"
    );
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(2)).unwrap();
    frame(&mut runtime);
    assert!(
        observations.borrow().is_empty(),
        "still no cached constraints to rebuild with"
    );

    overlay.remove(top.id()).unwrap();
    frame(&mut runtime);
    let (version, last_constraints) = observations.borrow()[0];
    assert_eq!(version, 2);
    let before = measured.get();
    assert!(before > 0);
    overlay.insert(top);
    frame(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&builder_key), Some(builder));
    runtime.schedule_update(builder, make_builder()).unwrap();
    assert_eq!(frame(&mut runtime), [TOP]);
    assert_eq!(
        &*observations.borrow(),
        &[(2, last_constraints), (2, last_constraints)]
    );
    runtime.schedule_update(root, scene(3)).unwrap();
    assert_eq!(frame(&mut runtime), [TOP]);
    assert_eq!(
        &*observations.borrow(),
        &[
            (2, last_constraints),
            (2, last_constraints),
            (3, last_constraints)
        ]
    );
    assert_eq!(
        measured.get(),
        before,
        "the hidden child's layout did not run"
    );
}

#[test]
fn toggling_or_inserting_an_opaque_entry_does_not_rebuild_retained_children() {
    use std::cell::Cell;

    for insert_after_mount in [false, true] {
        let overlay = Overlay::new();
        let calls = std::array::from_fn::<_, 3, _>(|_| Rc::new(Cell::new(0)));
        let make = |which: usize, key, color| {
            let count = calls[which].clone();
            let child: Widget = Builder::new(move |_| {
                count.set(count.get() + 1);
                Widget::box_(Size::new(10., 10.), color).with_key(key)
            })
            .into();
            let entry = OverlayEntry::new(child);
            entry.set_maintain_state(true);
            entry
        };
        let bottom = make(0, "build bottom", BASE);
        let middle = make(1, "build middle", NEW1);
        let top = make(2, "build top", TOP);
        overlay.insert(bottom);
        if !insert_after_mount {
            overlay.insert(middle.clone());
        }
        let top_id = overlay.insert(top);
        let mut runtime = Runtime::new(overlay.host()).unwrap();
        assert_eq!(
            frame(&mut runtime),
            if insert_after_mount {
                vec![BASE, TOP]
            } else {
                vec![BASE, NEW1, TOP]
            }
        );
        assert_eq!(
            calls.each_ref().map(|value| value.get()),
            [1, u32::from(!insert_after_mount), 1]
        );
        let bottom_key = Key::from("build bottom");
        let retained_bottom = runtime.tree().element_with_key(&bottom_key).unwrap();

        middle.set_opaque(true);
        if insert_after_mount {
            overlay.insert_below(top_id, middle.clone()).unwrap();
        }
        assert_eq!(frame(&mut runtime), [NEW1, TOP]);
        assert_eq!(calls.each_ref().map(|value| value.get()), [1, 1, 1]);
        assert_eq!(
            runtime.tree().element_with_key(&bottom_key),
            Some(retained_bottom)
        );

        middle.set_opaque(false);
        assert_eq!(frame(&mut runtime), [BASE, NEW1, TOP]);
        assert_eq!(calls.each_ref().map(|value| value.get()), [1, 1, 1]);
    }
}

#[test]
fn lookup_boundary_hides_the_outer_overlay_but_not_a_nearer_host() {
    use incular_widgets::{Column, LookupBoundary, SizedBox};
    use std::cell::Cell;

    let root = Overlay::new();
    let child = Overlay::new();
    let outer_inside = Rc::new(Cell::new(false));
    let inner_found = Rc::new(Cell::new(None));
    let inner = child.insert(OverlayEntry::new(Builder::new({
        let inner_found = inner_found.clone();
        move |context| {
            inner_found.set(
                Overlay::maybe_of(context)
                    .and_then(|host| host.entries().first().map(OverlayEntry::id)),
            );
            SizedBox::square(10.).into()
        }
    })));
    root.insert(OverlayEntry::new(LookupBoundary::new(Column::new([
        Widget::from(Builder::new({
            let outer_inside = outer_inside.clone();
            move |context| {
                assert!(Overlay::maybe_of(context).is_none());
                outer_inside.set(true);
                SizedBox::square(10.).into()
            }
        })),
        incular_widgets::Expanded::new(child.host()).into(),
    ]))));
    let mut runtime = Runtime::new(root.host()).unwrap();
    frame(&mut runtime);
    assert!(outer_inside.get());
    assert_eq!(inner_found.get(), Some(inner));
}

#[test]
fn mount_notifications_follow_the_retained_frame_and_can_repeat_after_removal() {
    let overlay = Overlay::new();
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    frame(&mut runtime);
    let tested = OverlayEntry::new(Widget::box_(Size::new(10., 10.), BASE));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _observe = tested
        .add_mount_listener({
            let seen = seen.clone();
            move |mounted| seen.borrow_mut().push(mounted)
        })
        .unwrap();

    for cycle in 0..2 {
        overlay.insert(tested.clone());
        assert!(!tested.mounted());
        assert_eq!(seen.borrow().len(), cycle * 2);
        frame(&mut runtime);
        assert!(tested.mounted());
        assert_eq!(seen.borrow().last().copied(), Some(true));

        tested.try_remove().unwrap();
        assert!(tested.mounted());
        assert_eq!(seen.borrow().len(), cycle * 2 + 1);
        frame(&mut runtime);
        assert!(!tested.mounted());
        assert_eq!(seen.borrow().last().copied(), Some(false));
    }
    assert_eq!(&*seen.borrow(), &[true, false, true, false]);
    tested.try_dispose().unwrap();
}

#[test]
fn earlier_listeners_receive_final_unmount_after_detaching_and_disposing() {
    use incular_navigation::OverlayEntryLifecycleError;

    let overlay = Overlay::new();
    let tested = OverlayEntry::new(Widget::box_(Size::new(10., 10.), BASE));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _observe = tested
        .add_mount_listener({
            let seen = seen.clone();
            move |mounted| seen.borrow_mut().push(mounted)
        })
        .unwrap();
    overlay.insert(tested.clone());
    assert_eq!(
        tested.try_dispose(),
        Err(OverlayEntryLifecycleError::StillAttached)
    );
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    frame(&mut runtime);
    assert_eq!(&*seen.borrow(), &[true]);

    tested.try_remove().unwrap();
    assert_eq!(
        tested.try_remove(),
        Err(OverlayEntryLifecycleError::NotAttached)
    );
    tested.try_dispose().unwrap();
    assert!(
        tested.mounted(),
        "the old frame still owns the actual mount"
    );
    assert_eq!(&*seen.borrow(), &[true]);
    frame(&mut runtime);
    assert_eq!(&*seen.borrow(), &[true, false]);
    assert!(!tested.mounted());
    assert!(matches!(
        tested.add_mount_listener(|_| panic!("disposed entry must not subscribe")),
        Err(OverlayEntryLifecycleError::AlreadyDisposed)
    ));
    assert_eq!(
        overlay.try_insert(tested),
        Err(OverlayInsertError::DisposedEntry)
    );
}

#[test]
fn a_detached_entry_can_be_disposed_without_mounted_state() {
    use incular_navigation::OverlayEntryLifecycleError;

    let entry = OverlayEntry::new(Widget::box_(Size::new(10., 10.), BASE));
    assert!(!entry.mounted());
    entry.try_dispose().unwrap();
    assert!(matches!(
        entry.add_mount_listener(|_| {}),
        Err(OverlayEntryLifecycleError::AlreadyDisposed)
    ));
    assert_eq!(
        entry.try_dispose(),
        Err(OverlayEntryLifecycleError::AlreadyDisposed)
    );
}

#[test]
fn the_topmost_visible_sizing_entry_sets_an_unbounded_manual_hosts_size() {
    use incular_widgets::{Directionality, SizedBox, Text, TextDirection, UnconstrainedBox};

    let overlay = Overlay::new();
    let base = OverlayEntry::new(SizedBox::from_dimensions(
        Some(123.),
        Some(456.),
        None::<Widget>,
    ));
    base.set_opaque(true);
    base.set_can_size_overlay(true);
    overlay.insert(base);

    let host_key = Key::from("content sized overlay");
    let scene = Directionality::new(
        TextDirection::Ltr,
        UnconstrainedBox::new(overlay.host().with_key(host_key.clone())),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let dimensions = |runtime: &Runtime| {
        let node = runtime.tree().element_with_key(&host_key).unwrap();
        runtime.tree().element_bounds(node).unwrap().size
    };
    let label = |label| -> Widget { Widget::from(Text::new(label)).with_key(label) };
    frame(&mut runtime);
    assert_eq!(dimensions(&runtime), Size::new(123., 456.));

    let hello = overlay.insert(OverlayEntry::new(SizedBox::from_dimensions(
        Some(600.),
        Some(600.),
        Some(label("Hello")),
    )));
    frame(&mut runtime);
    assert_eq!(dimensions(&runtime), Size::new(123., 456.));
    let hello_at = runtime
        .tree()
        .element_with_key(&Key::from("Hello"))
        .unwrap();

    let world = OverlayEntry::new(SizedBox::from_dimensions(
        Some(222.),
        Some(111.),
        Some(label("World")),
    ));
    world.set_can_size_overlay(true);
    let world = overlay.insert(world);
    frame(&mut runtime);
    assert_eq!(dimensions(&runtime), Size::new(222., 111.));
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("Hello")),
        Some(hello_at)
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("World"))
            .is_some()
    );

    overlay.remove(hello).unwrap();
    frame(&mut runtime);
    assert_eq!(dimensions(&runtime), Size::new(222., 111.));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("Hello"))
            .is_none()
    );

    overlay.remove(world).unwrap();
    frame(&mut runtime);
    assert_eq!(dimensions(&runtime), Size::new(123., 456.));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("World"))
            .is_none()
    );
}

#[test]
fn an_overlay_without_a_suitable_sizing_entry_reports_the_invalid_configuration() {
    use incular_widgets::{Clip, Positioned, SizedBox, UnconstrainedBox, internal::TreeError};

    for scenario in [
        "no child",
        "only positioned",
        "ineligible child",
        "always size",
    ] {
        let overlay = Overlay::new();
        let denied = match scenario {
            "no child" => None,
            "only positioned" => {
                let entry = OverlayEntry::new(Positioned::new(SizedBox::square(10.)).left(0.));
                entry.set_can_size_overlay(true);
                Some(entry)
            }
            "ineligible child" | "always size" => Some(OverlayEntry::new(SizedBox::square(10.))),
            _ => unreachable!(),
        };
        if let Some(entry) = denied {
            overlay.insert(entry);
        }
        let always = scenario == "always size";
        let host = overlay.host_with_sizing(Clip::HardEdge, always);
        let scene = if always {
            host
        } else {
            UnconstrainedBox::new(host).into()
        };
        let mut runtime = Runtime::new(scene).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        let error = runtime
            .run_frame(viewport)
            .expect_err("invalid overlay must report an error");
        let summary = if always {
            "Overlay was asked to size itself to content but does not have a suitable child."
        } else {
            "Overlay was given infinite constraints and cannot be sized by a suitable child."
        };
        assert!(
            matches!(error.into_cause(), TreeError::InvalidWidgetConfiguration {
            widget: "Overlay", reason
        } if reason == summary)
        );

        let fix = OverlayEntry::new(SizedBox::square(40.));
        fix.set_can_size_overlay(true);
        overlay.insert(fix.clone());
        runtime.run_frame(viewport).unwrap();
        assert!(
            fix.mounted(),
            "repair should recover the same host: {scenario}"
        );
    }
}

#[test]
fn wrapping_replaces_the_base_child_without_replacing_the_overlay_state() {
    use incular_widgets::{Center, Directionality, Positioned, Text, TextDirection};

    let captured = Rc::new(RefCell::new(None::<Overlay>));
    let scene = |label: &'static str| {
        let captured = captured.clone();
        let child = Center::new(Builder::new(move |context| {
            *captured.borrow_mut() = Overlay::maybe_of(context);
            Widget::from(Text::new(label)).with_key(label)
        }));
        Directionality::new(TextDirection::Ltr, Overlay::wrap(child)).into()
    };
    let mut runtime = Runtime::new(scene("Hello World")).unwrap();
    frame(&mut runtime);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("Hello World"))
            .is_some()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("Bye, bye"))
            .is_none()
    );
    let existing = captured.borrow().as_ref().unwrap().clone();

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene("Bye, bye"))
        .unwrap();
    frame(&mut runtime);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("Hello World"))
            .is_none()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("Bye, bye"))
            .is_some()
    );
    let effect = OverlayEntry::new(
        Positioned::new(Widget::box_(Size::new(10., 10.), INSERTED))
            .left(0.)
            .top(0.)
            .width(10.)
            .height(10.),
    );
    existing.insert(effect.clone());
    assert_eq!(frame(&mut runtime), [INSERTED]);
    assert!(effect.mounted());
}

#[test]
fn a_wrapped_overlay_sizes_from_its_child_when_unbounded_or_explicitly_requested() {
    use incular_widgets::{Center, Clip, ConstrainedBox, SizedBox, UnconstrainedBox};

    for always in [false, true] {
        let base = SizedBox::from_dimensions(Some(123.), Some(456.), None::<Widget>);
        let key = Key::from("wrapped size");
        let wrapped = if always {
            Overlay::wrap_with_sizing(base, Clip::HardEdge, true)
        } else {
            Overlay::wrap(Center::new(base))
        };
        let host = wrapped.with_key(key.clone());
        let contents = if always {
            Widget::from(ConstrainedBox::new(
                Constraints::loose(Size::new(800., 600.)),
                host,
            ))
        } else {
            host
        };
        let mut runtime = Runtime::new(UnconstrainedBox::new(contents).into()).unwrap();
        frame(&mut runtime);
        let id = runtime.tree().element_with_key(&key).unwrap();
        assert_eq!(
            runtime.tree().element_bounds(id).unwrap().size,
            Size::new(123., 456.),
            "always_size_to_content={always}"
        );
    }
}

#[test]
fn a_covered_maintained_entry_can_supply_size_without_becoming_interactive() {
    use incular_widgets::{
        Clip, ConstrainedBox, Directionality, Positioned, SizedBox, Text, TextDirection,
        UnconstrainedBox, internal::TreeError,
    };

    let overlay = Overlay::new();
    let taps = Rc::new(RefCell::new(Vec::new()));
    let target = |label: &'static str| -> Widget {
        GestureDetector::new(Text::new(label))
            .behavior(incular_widgets::HitTestBehavior::Opaque)
            .on_tap({
                let taps = taps.clone();
                move || taps.borrow_mut().push(label)
            })
            .into()
    };
    let bottom = OverlayEntry::new(
        Widget::from(SizedBox::from_dimensions(
            Some(123.),
            Some(456.),
            Some(target("bottom")),
        ))
        .with_key("bottom retained"),
    );
    bottom.set_maintain_state(true);
    bottom.set_can_size_overlay(true);
    overlay.insert(bottom.clone());
    let top = OverlayEntry::new(
        Positioned::new(target("top"))
            .left(0.)
            .top(0.)
            .width(40.)
            .height(40.),
    );
    top.set_opaque(true);
    let host_key = Key::from("covered sizing host");
    let bottom_key = Key::from("bottom retained");
    let host = overlay
        .host_with_sizing(Clip::HardEdge, true)
        .with_key(host_key.clone());
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            UnconstrainedBox::new(ConstrainedBox::new(
                Constraints::loose(Size::new(800., 600.)),
                host,
            )),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let id = runtime.tree().element_with_key(&host_key).unwrap();
    let measured = runtime.tree().element_bounds(id).unwrap();
    assert_eq!(measured.size, Size::new(123., 456.));
    let original = runtime.tree().element_with_key(&bottom_key).unwrap();

    overlay.insert(top);
    frame(&mut runtime);
    assert_eq!(runtime.tree().element_bounds(id), Some(measured));
    assert_eq!(runtime.tree().element_with_key(&bottom_key), Some(original));
    let has_label = |label| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    assert!(!has_label("bottom"));
    assert!(has_label("top"));
    for (point, expected) in [
        (Offset::new(70., 75.), vec![]),
        (Offset::new(10., 10.), vec!["top"]),
    ] {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: measured.origin + point,
            });
        }
        assert_eq!(&*taps.borrow(), &expected);
    }

    bottom.set_maintain_state(false);
    assert!(matches!(
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .map_err(TreeError::into_cause),
        Err(TreeError::InvalidWidgetConfiguration {
            widget: "Overlay",
            ..
        })
    ));
}

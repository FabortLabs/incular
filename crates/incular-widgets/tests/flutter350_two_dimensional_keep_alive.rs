use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_scroll::ScrollController;
use incular_widgets::{
    AutomaticKeepAliveClient, AutomaticKeepAliveClientController, CacheExtentStyle, ChildVicinity,
    GlobalKey, KeepAlive, Semantics, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget,
    internal::WidgetTree,
};

const LABEL: &str = "retained first grid cell";

fn frame(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(200.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let display = tree.try_paint().unwrap();
    tree.update_semantics();
    display
}

fn is_semantic(tree: &WidgetTree) -> bool {
    tree.semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(LABEL))
}

fn is_painted(display: &DisplayList) -> bool {
    display.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::Rect {
                color: Color::BLACK,
                ..
            }
        )
    })
}

#[test]
fn keep_alive_diagnostic_names_both_supported_ancestors() {
    // Flutter widgets/keep_alive_test.dart:42 asks for the diagnostic even
    // with a disabled request before either kind of viewport is mounted.
    for requested in [false, true] {
        let keep_alive = KeepAlive::new(requested, Widget::box_(Size::new(10., 10.), Color::BLACK));
        assert_eq!(
            keep_alive.debug_typical_ancestor_widget_description(),
            "SliverWithKeepAliveWidget or TwoDimensionalViewport"
        );
        assert_eq!(keep_alive.request().keep_alive, requested);
    }
}

#[test]
fn automatic_keep_alive_parks_the_same_cell_and_releases_it_offscreen() {
    let h = ScrollController::new();
    let v = ScrollController::new();
    let key = GlobalKey::new();
    let client = AutomaticKeepAliveClientController::default();
    let builds = Rc::new(Cell::new(0));
    let delegate = TwoDimensionalChildDelegate::new(6, 1, {
        let client = client.clone();
        let builds = builds.clone();
        move |vicinity| {
            let size = Size::new(200.0, 200.0);
            if vicinity != ChildVicinity::new(0, 0) {
                return Some(Widget::box_(size, Color::WHITE));
            }
            builds.set(builds.get() + 1);
            let leaf = Semantics::new(Widget::box_(size, Color::BLACK))
                .container(true)
                .label(LABEL);
            Some(Widget::from(AutomaticKeepAliveClient::new(client.clone(), leaf)).with_key(key))
        }
    });
    let mut viewport = TwoDimensionalViewport::new(delegate, h, v.clone(), 200.0, 200.0);
    viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    let mut tree = WidgetTree::new();
    tree.mount(viewport.into()).unwrap();
    let slot = |tree: &WidgetTree| tree.element_with_key(&key.into());

    let display = frame(&mut tree);
    assert!(slot(&tree).is_some());
    assert!(is_semantic(&tree));
    assert!(is_painted(&display));
    assert_eq!(builds.get(), 1);

    assert!(v.jump_to(v.max_offset()));
    assert_eq!(v.offset(), 600.0);
    let _ = frame(&mut tree);
    assert!(slot(&tree).is_none());

    assert!(v.jump_to(0.0));
    let _ = frame(&mut tree);
    let kept = slot(&tree).unwrap();
    assert_eq!(builds.get(), 2);
    client.set_want_keep_alive(true);

    assert!(v.jump_to(v.max_offset()));
    let display = frame(&mut tree);
    assert_eq!(
        slot(&tree),
        Some(kept),
        "the state was unmounted instead of parked"
    );
    assert!(!is_painted(&display));
    assert!(!is_semantic(&tree));
    let hit = tree.hit_test(Offset::new(20.0, 20.0)).unwrap();
    assert_ne!(tree.element_for_render(hit), Some(kept));

    assert!(v.jump_to(0.0));
    assert!(is_painted(&frame(&mut tree)));
    assert!(is_semantic(&tree));
    assert_eq!(slot(&tree), Some(kept));
    assert_eq!(
        builds.get(),
        2,
        "returning to a kept cell must not invoke its builder"
    );

    assert!(v.jump_to(v.max_offset()));
    let _ = frame(&mut tree);
    assert_eq!(slot(&tree), Some(kept));
    client.set_want_keep_alive(false);
    let display = frame(&mut tree);
    assert!(
        slot(&tree).is_none(),
        "the parked cell must be evicted after release even without another scroll"
    );
    assert!(!is_painted(&display));
    assert!(!is_semantic(&tree));
}

fn mount_keep_alive_probe(
    eager_list: bool,
    automatic: bool,
) -> (
    WidgetTree,
    ScrollController,
    GlobalKey,
    AutomaticKeepAliveClientController,
) {
    let key = GlobalKey::new();
    let client = AutomaticKeepAliveClientController::new(true);
    let make = {
        let client = client.clone();
        move |row| {
            let color = if row == 0 { Color::BLACK } else { Color::WHITE };
            let leaf = Widget::box_(Size::new(200.0, 200.0), color);
            if row == 0 {
                Widget::from(AutomaticKeepAliveClient::new(client.clone(), leaf)).with_key(key)
            } else {
                leaf
            }
        }
    };
    let delegate = if eager_list {
        TwoDimensionalChildDelegate::from_rows((0..6).map(|row| vec![make(row)]).collect())
    } else {
        TwoDimensionalChildDelegate::new(6, 1, move |cell| Some(make(cell.y_index)))
    };
    // Exercise the default, not an explicit opt-in.
    let delegate = if automatic {
        delegate
    } else {
        delegate.add_automatic_keep_alives(false)
    };
    let v = ScrollController::new();
    let mut viewport =
        TwoDimensionalViewport::new(delegate, ScrollController::new(), v.clone(), 200.0, 200.0);
    viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    let mut tree = WidgetTree::new();
    tree.mount(viewport.into()).unwrap();
    (tree, v, key, client)
}

#[test]
fn eager_rows_automatically_keep_alive_and_release_an_offscreen_cell() {
    let (mut tree, v, key, client) = mount_keep_alive_probe(true, true);
    assert!(is_painted(&frame(&mut tree)));
    let element = tree.element_with_key(&key.into()).unwrap();
    assert!(v.jump_to(v.max_offset()));
    assert!(!is_painted(&frame(&mut tree)));
    assert_eq!(tree.element_with_key(&key.into()), Some(element));

    assert!(v.jump_to(0.0));
    assert!(is_painted(&frame(&mut tree)));
    assert_eq!(tree.element_with_key(&key.into()), Some(element));
    assert!(v.jump_to(v.max_offset()));
    let _ = frame(&mut tree);
    client.set_want_keep_alive(false);
    assert!(!is_painted(&frame(&mut tree)));
    assert!(tree.element_with_key(&key.into()).is_none());
}

#[test]
fn both_delegate_types_discard_cells_when_automatic_keep_alive_is_disabled() {
    for eager_list in [false, true] {
        let (mut tree, v, key, client) = mount_keep_alive_probe(eager_list, false);
        assert!(is_painted(&frame(&mut tree)));
        let before = tree.element_with_key(&key.into()).unwrap();
        assert!(client.want_keep_alive());
        assert!(v.jump_to(v.max_offset()));
        assert!(!is_painted(&frame(&mut tree)));
        assert!(tree.element_with_key(&key.into()).is_none());

        assert!(v.jump_to(0.0));
        assert!(is_painted(&frame(&mut tree)));
        let after = tree.element_with_key(&key.into()).unwrap();
        assert_ne!(before, after);
    }
}

#[test]
fn a_focused_editor_keeps_its_input_client_when_its_cell_is_parked() {
    use incular_config::TextDirection;
    use incular_text::TextEditingController;
    use incular_widgets::EditableText;

    let key = GlobalKey::new();
    let editing = TextEditingController::with_text("keep this draft");
    let delegate = TwoDimensionalChildDelegate::new(6, 1, {
        let editing = editing.clone();
        move |cell| {
            if cell.y_index == 0 {
                Some(
                    Widget::from(
                        EditableText::new(editing.clone()).text_direction(TextDirection::Ltr),
                    )
                    .with_key(key),
                )
            } else {
                Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
            }
        }
    });
    let v = ScrollController::new();
    let mut viewport =
        TwoDimensionalViewport::new(delegate, ScrollController::new(), v.clone(), 200.0, 200.0);
    viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    let mut tree = WidgetTree::new();
    tree.mount(viewport.into()).unwrap();
    let _ = frame(&mut tree);
    let editor = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(tree.text_field_at(Offset::new(10.0, 10.0)), Some(editor));
    let client = tree.text_field_client_id(editor).unwrap();
    tree.set_focused(editor, true, Instant::now()).unwrap();
    assert!(v.jump_to(v.max_offset()));
    let _ = frame(&mut tree);
    assert_eq!(tree.element_with_key(&key.into()), Some(editor));
    assert_eq!(tree.text_field_client_id(editor), Some(client));
    assert_eq!(tree.text_field_at(Offset::new(10.0, 10.0)), None);

    tree.set_focused(editor, false, Instant::now()).unwrap();
    let _ = frame(&mut tree);
    assert!(tree.element_with_key(&key.into()).is_none());
    assert!(v.jump_to(0.0));
    let _ = frame(&mut tree);
    let remounted = tree.element_with_key(&key.into()).unwrap();
    assert_ne!(tree.text_field_client_id(remounted), Some(client));
    assert_eq!(editing.value().text, "keep this draft");
}

#[test]
fn explicit_parent_data_parks_and_releases_the_same_two_dimensional_cell() {
    use incular_widgets::KeepAlive;

    for initially_kept in [false, true] {
        let key = GlobalKey::new();
        let make = move |keep| {
            let leaf = Semantics::new(Widget::box_(Size::new(200., 200.), Color::BLACK))
                .container(true)
                .label(LABEL);
            Widget::from(KeepAlive::new(keep, leaf)).with_key(key)
        };
        let controller = ScrollController::new();
        let delegate = TwoDimensionalChildDelegate::new(6, 1, move |vicinity| {
            Some(if vicinity == ChildVicinity::new(0, 0) {
                make(initially_kept)
            } else {
                Widget::box_(Size::new(200., 200.), Color::WHITE)
            })
        })
        .add_automatic_keep_alives(false)
        .add_repaint_boundaries(false);
        let mut viewport = TwoDimensionalViewport::new(
            delegate,
            ScrollController::new(),
            controller.clone(),
            200.,
            200.,
        );
        viewport.set_cache_extent(0., CacheExtentStyle::Pixels);
        let mut tree = WidgetTree::new();
        tree.mount(viewport.into()).unwrap();
        assert!(is_painted(&frame(&mut tree)));
        let first = tree.element_with_key(&key.into()).unwrap();
        if !initially_kept {
            let layouts = tree.diagnostics().layouts;
            tree.update(first, make(true)).unwrap();
            assert!(is_painted(&frame(&mut tree)));
            assert_eq!(tree.diagnostics().layouts, layouts);
        }

        assert!(controller.jump_to(600.));
        assert!(!is_painted(&frame(&mut tree)));
        assert_eq!(
            tree.element_with_key(&key.into()),
            Some(first),
            "initial={initially_kept}"
        );
        assert!(!is_semantic(&tree));
        assert!(controller.jump_to(0.));
        assert!(is_painted(&frame(&mut tree)));
        assert_eq!(tree.element_with_key(&key.into()), Some(first));
        assert!(controller.jump_to(600.));
        assert!(!is_painted(&frame(&mut tree)));
        tree.update(first, make(false)).unwrap();
        assert!(!is_painted(&frame(&mut tree)));
        assert!(!tree.element_exists(first));
        assert_eq!(controller.offset(), 600.);
    }
}

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{
    Align, Alignment, SlottedRenderObjectWidget, UniqueKey, Widget,
    internal::{Key, TreeError, WidgetTree},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Diagonal {
    TopLeft,
    BottomRight,
}
use Diagonal::{BottomRight, TopLeft};
type Slot = Option<Diagonal>;

const YELLOW: Color = Color::rgba(255, 255, 0, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);

fn fixture(
    slots: impl IntoIterator<Item = (Slot, Widget)>,
    paint_order: impl IntoIterator<Item = Slot>,
) -> Widget {
    let diagonal = SlottedRenderObjectWidget::try_new(slots, |_, context| {
        let mut offset = Offset::ZERO;
        let mut result = Size::ZERO;
        for slot in [Some(TopLeft), Some(BottomRight), None] {
            let Some(size) = context.layout_child(&slot, Constraints::default()).unwrap() else {
                assert!(!context.has_child(&slot));
                continue;
            };
            assert!(context.position_child(
                &slot,
                if slot == Some(BottomRight) {
                    offset
                } else {
                    Offset::ZERO
                }
            ));
            if slot == Some(TopLeft) {
                offset = Offset::new(size.width, size.height);
            }
            result.width += size.width;
            result.height += size.height;
        }
        result
    })
    .unwrap()
    .with_slot_debug_names(|slot| match slot {
        Some(TopLeft) => "topLeft".to_owned(),
        Some(BottomRight) => "bottomRight".to_owned(),
        None => "unnamed".to_owned(),
    })
    .paint_order(paint_order);
    Align::new(
        Alignment::TOP_LEFT,
        Widget::from(diagonal).with_key("diagonal"),
    )
    .into()
}

fn diagonal(slots: impl IntoIterator<Item = (Slot, Widget)>) -> Widget {
    fixture(slots, [Some(TopLeft), Some(BottomRight)])
}

fn paint(tree: &mut WidgetTree) -> Vec<Color> {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

fn node(tree: &WidgetTree, key: impl Into<Key>) -> incular_widgets::internal::ElementId {
    tree.element_with_key(&key.into()).unwrap()
}

fn block(width: f32, height: f32, color: Color, key: impl Into<Key>) -> Widget {
    Widget::box_(Size::new(width, height), color).with_key(key)
}

#[test]
fn a_custom_slotted_parent_sizes_itself_and_paints_at_measured_child_offsets() {
    let mut tree = WidgetTree::new();
    let update =
        |tree: &mut WidgetTree, root, items: &[(Slot, Widget)], size, expected_paint: &[Color]| {
            let descriptor = diagonal(items.iter().cloned());
            tree.update(root, descriptor).unwrap();
            assert_eq!(paint(tree), expected_paint);
            assert_eq!(tree.element_layout_size(node(tree, "diagonal")), Some(size));
            let positions = items
                .iter()
                .map(|(_, child)| {
                    tree.element_bounds(node(tree, child.key().unwrap().clone()))
                        .unwrap()
                })
                .collect::<Vec<_>>();
            positions
        };
    let top = |w, h| block(w, h, YELLOW, "top");
    let bottom = |w, h| block(w, h, GREEN, "bottom");
    let root = tree
        .mount(diagonal([
            (Some(TopLeft), top(80., 100.)),
            (Some(BottomRight), bottom(110., 120.)),
        ]))
        .unwrap();
    assert_eq!(paint(&mut tree), [YELLOW, GREEN]);
    assert_eq!(
        tree.element_layout_size(node(&tree, "diagonal")),
        Some(Size::new(190., 220.))
    );
    assert_eq!(
        tree.element_bounds(node(&tree, "top")),
        Some(Rect::from_origin_size(Offset::ZERO, Size::new(80., 100.)))
    );
    assert_eq!(
        tree.element_bounds(node(&tree, "bottom")),
        Some(Rect::from_origin_size(
            Offset::new(80., 100.),
            Size::new(110., 120.)
        ))
    );
    let prior_bottom = node(&tree, "bottom");
    let rects = update(
        &mut tree,
        root,
        &[
            (Some(TopLeft), top(100., 200.)),
            (Some(BottomRight), bottom(210., 220.)),
        ],
        Size::new(310., 420.),
        &[YELLOW, GREEN],
    );
    assert_eq!(
        rects,
        [
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 200.)),
            Rect::from_origin_size(Offset::new(100., 200.), Size::new(210., 220.)),
        ]
    );
    assert_eq!(node(&tree, "bottom"), prior_bottom);
    let fresh = UniqueKey::new();
    let rects = update(
        &mut tree,
        root,
        &[
            (Some(TopLeft), top(100., 200.)),
            (Some(BottomRight), block(220., 230., GREEN, fresh)),
        ],
        Size::new(320., 430.),
        &[YELLOW, GREEN],
    );
    assert_eq!(
        rects[1],
        Rect::from_origin_size(Offset::new(100., 200.), Size::new(220., 230.))
    );
    assert_ne!(node(&tree, fresh), prior_bottom);
    update(
        &mut tree,
        root,
        &[(Some(TopLeft), top(100., 200.))],
        Size::new(100., 200.),
        &[YELLOW],
    );
    update(&mut tree, root, &[], Size::ZERO, &[]);
    tree.update(
        root,
        Align::new(
            Alignment::TOP_LEFT,
            Widget::box_(Size::ZERO, Color::TRANSPARENT),
        )
        .into(),
    )
    .unwrap();
    paint(&mut tree);
    assert!(tree.element_with_key(&Key::from("diagonal")).is_none());
    tree.verify_invariants().unwrap();
}

#[test]
fn local_keys_follow_their_children_between_named_and_null_slots() {
    let a = block(10., 10., YELLOW, "a");
    let b = block(100., 100., GREEN, "b");
    let c = block(50., 50., RED, "c");
    let scene = |a: Option<&Widget>, b: Option<&Widget>, c: Option<&Widget>| {
        diagonal(
            [(None, c), (Some(TopLeft), a), (Some(BottomRight), b)]
                .into_iter()
                .filter_map(|(slot, child)| child.cloned().map(|widget| (slot, widget))),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Some(&a), Some(&b), Some(&c))).unwrap();
    assert_eq!(paint(&mut tree), [YELLOW, GREEN]);
    let elements = ["a", "b", "c"].map(|key| node(&tree, key));
    let renders = elements.map(|element| tree.render_id(element).unwrap());
    let check = |tree: &WidgetTree, from: usize, origin: Offset| {
        let size = [10., 100., 50.][from];
        assert_eq!(tree.render_id(elements[from]), Some(renders[from]));
        assert_eq!(
            tree.element_bounds(elements[from]),
            Some(Rect::from_origin_size(origin, Size::new(size, size)))
        );
    };
    for (descriptor, front, back, hidden, colors) in [
        (
            scene(Some(&a), Some(&b), Some(&c)),
            0,
            1,
            2,
            [YELLOW, GREEN],
        ),
        (
            scene(Some(&b), Some(&a), Some(&c)),
            1,
            0,
            2,
            [GREEN, YELLOW],
        ),
        (scene(Some(&c), Some(&b), Some(&a)), 2, 1, 0, [RED, GREEN]),
    ] {
        tree.update(root, descriptor).unwrap();
        assert_eq!(paint(&mut tree), colors);
        check(&tree, front, Offset::ZERO);
        check(&tree, hidden, Offset::ZERO);
        let edge = [10., 100., 50.][front];
        check(&tree, back, Offset::new(edge, edge));
        assert!(!tree.paints_child(
            tree.render_id(node(&tree, "diagonal")).unwrap(),
            renders[hidden]
        ));
    }
    tree.update(root, scene(None, Some(&b), None)).unwrap();
    assert_eq!(paint(&mut tree), [GREEN]);
    check(&tree, 1, Offset::ZERO);
    assert!(tree.render_id(elements[0]).is_none() && tree.render_id(elements[2]).is_none());
    tree.update(root, scene(Some(&b), None, None)).unwrap();
    assert_eq!(paint(&mut tree), [GREEN]);
    check(&tree, 1, Offset::ZERO);
    tree.verify_invariants().unwrap();
}

#[test]
fn duplicate_explicit_keys_cannot_claim_different_slots() {
    let descriptor = diagonal([
        (None, block(50., 50., RED, "same")),
        (Some(TopLeft), block(10., 10., YELLOW, "same")),
        (Some(BottomRight), block(100., 100., GREEN, "same")),
    ]);
    let mut tree = WidgetTree::new();
    let err = tree.mount(descriptor).unwrap_err();
    let TreeError::DuplicateKey {
        key,
        parent_description,
        ..
    } = err
    else {
        panic!("expected a duplicate key, got {err:?}");
    };
    assert_eq!(key, Key::from("same"));
    assert!(
        parent_description
            .unwrap()
            .contains("SlottedRenderObjectWidget")
    );
}

#[test]
fn unkeyed_slots_keep_their_mounts_and_update_the_paint_subset_without_topology_changes() {
    let a = || Widget::box_(Size::new(20., 20.), YELLOW);
    let b = || Widget::box_(Size::new(90., 90.), RED);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(fixture(
            [(None, b()), (Some(TopLeft), a())],
            [Some(TopLeft)],
        ))
        .unwrap();
    assert_eq!(paint(&mut tree), [YELLOW]);
    let parent = node(&tree, "diagonal");
    let [null, top] = tree.children(parent).unwrap() else {
        panic!("two mounted slots")
    };
    let (null, top) = (*null, *top);
    let overlap = Offset::new(5., 5.);
    assert_eq!(tree.hit_test(overlap), tree.render_id(top));

    tree.update(root, fixture([(None, b()), (Some(TopLeft), a())], [None]))
        .unwrap();
    assert_eq!(paint(&mut tree), [RED]);
    assert_eq!(tree.hit_test(overlap), tree.render_id(null));
    assert_eq!(tree.children(parent), Some([null, top].as_slice()));
    assert!(!tree.paints_child(
        tree.render_id(parent).unwrap(),
        tree.render_id(top).unwrap()
    ));

    tree.update(root, fixture([(Some(TopLeft), a())], [Some(TopLeft)]))
        .unwrap();
    assert_eq!(paint(&mut tree), [YELLOW]);
    assert_eq!(tree.children(parent), Some([top].as_slice()));
    assert!(tree.render_id(null).is_none());
    tree.verify_invariants().unwrap();
}

#[test]
fn configured_slot_names_and_untyped_debug_fallback_are_distinct() {
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct OtherSlot(u32);
    let fallback = SlottedRenderObjectWidget::<OtherSlot>::try_new([], |_, _| Size::ZERO).unwrap();
    assert_eq!(
        fallback.debug_name_for_slot(&OtherSlot(17)),
        "OtherSlot(17)"
    );

    let diagonal = SlottedRenderObjectWidget::<Diagonal>::try_new([], |_, _| Size::ZERO)
        .unwrap()
        .with_slot_debug_names(|slot| match slot {
            TopLeft => "topLeft".to_owned(),
            BottomRight => "bottomRight".to_owned(),
        });
    assert_eq!(diagonal.debug_name_for_slot(&TopLeft), "topLeft");
    assert_eq!(diagonal.debug_name_for_slot(&BottomRight), "bottomRight");
}

#[test]
fn diagnostics_describe_actual_mounted_slot_children_in_order_with_their_geometry() {
    use incular_core::{DiagnosticLevel, DiagnosticsSerializationOptions};
    use std::{cell::Cell, rc::Rc};

    let target = diagonal([
        (Some(TopLeft), block(80., 100., YELLOW, "top")),
        (Some(BottomRight), block(110., 120., GREEN, "bottom")),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(target).unwrap();
    assert_eq!(paint(&mut tree), [YELLOW, GREEN]);
    let diagnostic = tree.element_diagnostics(node(&tree, "diagonal")).unwrap();
    let [top, bottom] = diagnostic.children() else {
        panic!("expected two live children")
    };
    let json = |child: &incular_core::DiagnosticsNode| {
        child.to_json(DiagnosticsSerializationOptions::default(), &())
    };
    assert_eq!(json(top)["name"], "topLeft");
    assert_eq!(json(bottom)["name"], "bottomRight");
    let report = diagnostic.to_string_deep(DiagnosticLevel::Info);
    for evidence in [
        "SlottedRenderBox",
        "topLeft:",
        "bottomRight:",
        "190.0",
        "220.0",
        "80.0",
        "100.0",
        "110.0",
        "120.0",
    ] {
        assert!(report.contains(evidence), "{evidence} missing:\n{report}");
    }
    assert!(report.find("topLeft:").unwrap() < report.find("bottomRight:").unwrap());

    let calls = Rc::new(Cell::new(0));
    let child = Widget::from(
        SlottedRenderObjectWidget::try_new(
            [(Some(TopLeft), block(80., 100., YELLOW, "top"))],
            |_, context| {
                context
                    .layout_child(&Some(TopLeft), Constraints::default())
                    .unwrap()
                    .unwrap()
            },
        )
        .unwrap()
        .with_slot_debug_names({
            let calls = calls.clone();
            move |_| {
                calls.set(calls.get() + 1);
                "lazy slot".into()
            }
        }),
    );
    let root = tree.mount(child).unwrap();
    paint(&mut tree);
    assert_eq!(calls.get(), 0, "naming stays off the frame path");
    let report = tree
        .element_diagnostics(root)
        .unwrap()
        .to_string_deep(DiagnosticLevel::Info);
    assert!(report.contains("lazy slot:"), "{report}");
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_custom_render_slot_moves_the_same_render_and_removal_retires_it() {
    use incular_core::DiagnosticsSerializationOptions;

    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    enum HalfSlot {
        Stable,
        Swapper(bool),
    }
    use HalfSlot::{Stable, Swapper};

    let blue = Color::rgba(0, 0, 255, 255);
    let scene = |swapper_top: bool, populated: bool| {
        let slots = populated.then(|| {
            [
                (Stable, block(0., 0., RED, "red")),
                (Swapper(swapper_top), block(0., 0., blue, "blue")),
            ]
        });
        Widget::from(
            SlottedRenderObjectWidget::try_new(slots.into_iter().flatten(), |limits, context| {
                let size = limits.biggest();
                let half = size.height / 2.;
                let blue_is_first = context.has_child(&Swapper(true));
                for (slot, first) in [
                    (Stable, !blue_is_first),
                    (Swapper(true), true),
                    (Swapper(false), false),
                ] {
                    let child = context
                        .layout_child(&slot, Constraints::tight(Size::new(size.width, half)))
                        .unwrap();
                    if child.is_some() {
                        assert!(
                            context.position_child(
                                &slot,
                                Offset::new(0., if first { 0. } else { half })
                            )
                        );
                    }
                }
                size
            })
            .unwrap()
            .with_slot_debug_names(|slot| match slot {
                Stable => "stable".into(),
                Swapper(top) => top.to_string(),
            }),
        )
    };
    let names = |tree: &WidgetTree, root| {
        tree.element_diagnostics(root)
            .unwrap()
            .children()
            .iter()
            .map(|node| {
                node.to_json(DiagnosticsSerializationOptions::default(), &())["name"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, true)).unwrap();
    assert_eq!(paint(&mut tree), [RED, blue]);
    let red = node(&tree, "red");
    let moved = node(&tree, "blue");
    let red_render = tree.render_id(red).unwrap();
    let moved_render = tree.render_id(moved).unwrap();
    let bounds =
        |origin_y| Rect::from_origin_size(Offset::new(0., origin_y), Size::new(800., 300.));
    assert_eq!(names(&tree, root), ["stable", "true"]);
    assert_eq!(tree.element_bounds(red), Some(bounds(300.)));
    assert_eq!(tree.element_bounds(moved), Some(bounds(0.)));

    tree.update(root, scene(false, true)).unwrap();
    assert_eq!(paint(&mut tree), [RED, blue]);
    assert_eq!(names(&tree, root), ["stable", "false"]);
    assert_eq!(node(&tree, "red"), red);
    assert_eq!(node(&tree, "blue"), moved);
    assert_eq!(tree.render_id(red), Some(red_render));
    assert_eq!(tree.render_id(moved), Some(moved_render));
    assert_eq!(tree.element_bounds(red), Some(bounds(0.)));
    assert_eq!(tree.element_bounds(moved), Some(bounds(300.)));

    tree.update(root, scene(false, false)).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert!(names(&tree, root).is_empty());
    assert!(tree.render_object_kind(red_render).is_none());
    assert!(tree.render_object_kind(moved_render).is_none());
    tree.verify_invariants().unwrap();
}

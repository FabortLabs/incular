use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_scroll::ScrollController;
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, GlobalKey, TwoDimensionalChildDelegate,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn cell() -> Widget {
    Widget::box_(Size::new(200.0, 200.0), Color::WHITE)
}

fn viewport(
    delegate: TwoDimensionalChildDelegate<Widget>,
    h: &ScrollController,
    v: &ScrollController,
    extent: f32,
    style: CacheExtentStyle,
) -> Widget {
    let mut viewport = TwoDimensionalViewport::new(delegate, h.clone(), v.clone(), 200.0, 200.0);
    viewport.set_cache_extent(extent, style);
    viewport.into()
}

fn frame(tree: &mut WidgetTree, size: Size) {
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
}

#[test]
fn mounted_viewport_republishes_both_dimensions_after_resize() {
    let h = ScrollController::new();
    let v = ScrollController::new();
    let a = Size::new(800.0, 600.0);
    let b = Size::new(300.0, 300.0);
    let view = viewport(
        TwoDimensionalChildDelegate::new(1, 1, |_| Some(cell())),
        &h,
        &v,
        0.0,
        CacheExtentStyle::Pixels,
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(view).unwrap();
    for size in [a, b] {
        frame(&mut tree, size);
        assert_eq!(tree.element_layout_size(root), Some(size));
        assert_eq!(h.viewport_extent(), size.width);
        assert_eq!(v.viewport_extent(), size.height);
        assert_eq!(h.max_offset(), 0.0);
        assert_eq!(v.max_offset(), 0.0);
    }
}

#[test]
fn replacing_the_delegate_retires_the_old_child_and_mounts_the_new_cell() {
    let h = ScrollController::new();
    let v = ScrollController::new();
    let old = GlobalKey::new();
    let new = GlobalKey::new();
    let view = |key| {
        viewport(
            TwoDimensionalChildDelegate::new(1, 1, move |_| Some(cell().with_key(key)))
                .add_repaint_boundaries(false),
            &h,
            &v,
            0.0,
            CacheExtentStyle::Pixels,
        )
    };
    let bounds = Size::new(800.0, 600.0);
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(old)).unwrap();
    frame(&mut tree, bounds);
    let before = tree.element_with_key(&old.into()).unwrap();
    assert_eq!(tree.children(root).unwrap(), &[before]);

    tree.update(root, view(new)).unwrap();
    frame(&mut tree, bounds);
    let after = tree.element_with_key(&new.into()).unwrap();
    assert_ne!(after, before);
    assert!(tree.element_with_key(&old.into()).is_none());
    assert_eq!(tree.children(root).unwrap(), &[after]);
}

#[test]
fn viewport_relative_cache_materializes_the_full_six_by_six_grid() {
    let requests = Rc::new(RefCell::new(BTreeSet::new()));
    let source = TwoDimensionalChildDelegate::new(6, 6, {
        let requests = requests.clone();
        move |vicinity| {
            assert!(requests.borrow_mut().insert(vicinity));
            Some(cell())
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(viewport(
            source,
            &ScrollController::new(),
            &ScrollController::new(),
            1.0,
            CacheExtentStyle::Viewport,
        ))
        .unwrap();
    frame(&mut tree, Size::new(800.0, 600.0));
    let expected: BTreeSet<_> = (0..6)
        .flat_map(|y| (0..6).map(move |x| ChildVicinity::new(x, y)))
        .collect();
    assert_eq!(tree.children(root).unwrap().len(), 36);
    assert_eq!(*requests.borrow(), expected);
}

#[test]
fn scrolling_only_builds_the_newly_entering_cache_cells() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let h = ScrollController::new();
    let v = ScrollController::new();
    let source = TwoDimensionalChildDelegate::new(6, 6, {
        let requests = requests.clone();
        move |vicinity| {
            requests.borrow_mut().push(vicinity);
            Some(cell())
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(viewport(source, &h, &v, 0.0, CacheExtentStyle::Pixels))
        .unwrap();
    let size = Size::new(800.0, 600.0);
    frame(&mut tree, size);
    let initial = requests.take();
    assert_eq!(initial.len(), 20);
    assert_eq!(initial[0], ChildVicinity::new(0, 0));
    let first = tree.children(root).unwrap()[0];

    assert!(!tree.has_dirty_dependencies());
    assert!(v.jump_to(1.0));
    assert!(tree.has_dirty_dependencies());
    frame(&mut tree, size);
    assert!(!tree.has_dirty_dependencies());
    assert_eq!(v.offset(), 1.0);
    assert!(requests.take().is_empty());
    assert_eq!(tree.children(root).unwrap()[0], first);
    assert_eq!(
        tree.element_bounds(first).unwrap().origin,
        Offset::new(0.0, -1.0)
    );

    assert!(v.jump_to(200.0));
    frame(&mut tree, size);
    assert_eq!(v.offset(), 200.0);
    assert_eq!(
        *requests.borrow(),
        (0..5).map(|x| ChildVicinity::new(x, 4)).collect::<Vec<_>>()
    );
    requests.borrow_mut().clear();
    assert!(h.jump_to(200.0));
    assert!(tree.has_dirty_dependencies());
    frame(&mut tree, size);
    assert!(!tree.has_dirty_dependencies());
    assert_eq!(
        *requests.borrow(),
        (1..5).map(|y| ChildVicinity::new(5, y)).collect::<Vec<_>>()
    );
}

#[test]
fn cache_boundary_jitter_retains_overlapping_cells_on_each_axis() {
    let size = Size::new(800.0, 600.0);
    for vertical in [false, true] {
        let horizontal = ScrollController::new();
        let vertical_controller = ScrollController::new();
        let moving = if vertical {
            &vertical_controller
        } else {
            &horizontal
        };
        let stationary = if vertical {
            &horizontal
        } else {
            &vertical_controller
        };
        let anchor = ChildVicinity::new(1, 1);
        let key = GlobalKey::new();
        let requests = Rc::new(RefCell::new(Vec::new()));
        let delegate = TwoDimensionalChildDelegate::new(6, 6, {
            let requests = requests.clone();
            move |vicinity| {
                requests.borrow_mut().push(vicinity);
                Some(if vicinity == anchor {
                    cell().with_key(key)
                } else {
                    cell()
                })
            }
        });
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(viewport(
                delegate,
                &horizontal,
                &vertical_controller,
                0.0,
                CacheExtentStyle::Pixels,
            ))
            .unwrap();
        frame(&mut tree, size);
        assert_eq!(requests.take().len(), 20);
        let original = tree.element_with_key(&key.into()).unwrap();
        let edge = |index| -> Vec<_> {
            if vertical {
                (0..5).map(|x| ChildVicinity::new(x, index)).collect()
            } else {
                (0..4).map(|y| ChildVicinity::new(index, y)).collect()
            }
        };
        for (pixels, expected) in [
            (1.0, vec![]),
            (199.0, vec![]),
            (200.0, edge(if vertical { 4 } else { 5 })),
            (201.0, vec![]),
            (199.0, edge(0)),
            (0.0, vec![]),
        ] {
            assert!(moving.jump_to(pixels));
            frame(&mut tree, size);
            assert_eq!(moving.offset(), pixels);
            assert_eq!(stationary.offset(), 0.0);
            assert_eq!(tree.children(root).unwrap().len(), 20);
            let mut built = requests.take();
            assert_eq!(
                built.len(),
                expected.len(),
                "vertical={vertical}, offset={pixels}"
            );
            built.sort_unstable();
            let mut expected = expected;
            expected.sort_unstable();
            assert_eq!(built, expected, "vertical={vertical}, offset={pixels}");
            assert_eq!(tree.element_with_key(&key.into()), Some(original));
            assert_eq!(
                tree.element_bounds(original).unwrap().origin,
                if vertical {
                    Offset::new(200.0, 200.0 - pixels)
                } else {
                    Offset::new(200.0 - pixels, 200.0)
                }
            );
        }
    }
}

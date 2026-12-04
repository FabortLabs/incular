//! Mounted seven-step counterpart to Flutter's global-key SliverBlock test.
use std::rc::Rc;

use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, GlobalObjectKey, ScrollCacheExtent, SizedBox, Sliver, SliverList, Text,
    Viewport, Widget,
    internal::{Key, WidgetTree},
};

type FrameCase = (&'static [usize], f32, &'static [(usize, u32)]);

#[test]
fn viewport_reorders_object_keyed_rows_with_the_pinned_state_generations() {
    let keys: [GlobalObjectKey; 9] =
        std::array::from_fn(|index| GlobalObjectKey::new(Rc::new(index + 1)));
    let controller = ScrollController::new();
    let scene = |generation: u32, order: &[usize]| {
        let rows = order.iter().copied().map(|id| {
            let text = Widget::with_mounted_value(
                move || generation,
                move |state, _| {
                    Widget::from(Text::new(format!("{id}:{state} "))).with_key(0x8000 + id as u64)
                },
            );
            Widget::from(SizedBox::new().height(100.).child(text)).with_key(keys[id - 1].clone())
        });
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::list(rows))];
        Directionality::new(
            TextDirection::Ltr,
            Viewport::new(slivers)
                .controller(controller.clone())
                .scroll_cache_extent(ScrollCacheExtent::pixels(0.)),
        )
        .into()
    };
    let normal = &[1, 2, 3, 4, 5, 6, 7, 8, 9];
    let adjacent = &[1, 2, 3, 5, 4, 6, 7, 8, 9];
    let frames: [FrameCase; 7] = [
        (
            normal,
            0.,
            &[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1)],
        ),
        (
            &[9, 8, 7, 6, 5, 4, 3, 2, 1],
            0.,
            &[(9, 2), (8, 2), (7, 2), (6, 1), (5, 1), (4, 1)],
        ),
        (
            normal,
            0.,
            &[(1, 3), (2, 3), (3, 3), (4, 1), (5, 1), (6, 1)],
        ),
        (
            &[1, 2, 3, 5, 6, 7, 8, 9],
            0.,
            &[(1, 3), (2, 3), (3, 3), (5, 1), (6, 1), (7, 4)],
        ),
        (
            normal,
            0.,
            &[(1, 3), (2, 3), (3, 3), (4, 5), (5, 1), (6, 1)],
        ),
        (
            adjacent,
            0.,
            &[(1, 3), (2, 3), (3, 3), (5, 1), (4, 5), (6, 1)],
        ),
        (
            adjacent,
            120.,
            &[(2, 3), (3, 3), (5, 1), (4, 5), (6, 1), (7, 7), (8, 7)],
        ),
    ];
    let expected_origins = |offset| {
        if offset == 0. {
            vec![0., 100., 200., 300., 400., 500.]
        } else {
            vec![-20., 80., 180., 280., 380., 480., 580.]
        }
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1, normal)).unwrap();
    for (index, (order, offset, expected)) in frames.into_iter().enumerate() {
        if index != 0 {
            tree.update(root, scene(index as u32 + 1, order)).unwrap();
        }
        if controller.offset() != offset {
            assert!(controller.jump_to(offset));
        }
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        assert_eq!(controller.offset(), offset);
        let mut visible = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            let id = index + 1;
            let Some(element) = tree.element_with_key(&Key::from(key.clone())) else {
                continue;
            };
            let bounds = tree.element_bounds(element).unwrap();
            if bounds.origin.y >= 600. || bounds.origin.y + 100. <= 0. {
                continue;
            }
            assert_eq!(bounds.origin.x, 0.);
            assert_eq!(bounds.size, Size::new(800., 100.));
            let text = tree
                .element_with_key(&Key::from(0x8000 + id as u64))
                .unwrap();
            let state = tree
                .with_element_context(text, |context| {
                    context.find_ancestor_state::<u32>().unwrap()
                })
                .unwrap();
            visible.push((bounds.origin.y, id, *state.value()));
        }
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            visible.iter().map(|&(y, _, _)| y).collect::<Vec<_>>(),
            expected_origins(offset),
            "frame {}",
            index + 1
        );
        assert_eq!(
            visible
                .iter()
                .map(|&(_, id, state)| (id, state))
                .collect::<Vec<_>>(),
            expected,
            "frame {}",
            index + 1
        );
        tree.verify_invariants().unwrap();
    }
}

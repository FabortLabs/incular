use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_text::TextEditingController;
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, EditableText, ScrollController, TwoDimensionalChildDelegate,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn viewport(
    data: TwoDimensionalChildDelegate<Widget>,
    h: &ScrollController,
    v: &ScrollController,
) -> Widget {
    let data = data
        .add_repaint_boundaries(false)
        .add_automatic_keep_alives(false);
    let mut view = TwoDimensionalViewport::new(data, h.clone(), v.clone(), 200.0, 200.0);
    view.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    view.into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
}

#[test]
fn keyed_cells_reorder_and_return_without_aliasing_or_replacing_live_elements() {
    let delegate = |positions: [ChildVicinity; 2]| {
        TwoDimensionalChildDelegate::new(6, 6, move |vicinity| {
            let leaf = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
            Some(
                if let Some(index) = (0..2).find(|&index| positions[index] == vicinity) {
                    leaf.with_key(index as u64 + 1)
                } else {
                    leaf
                },
            )
        })
    };
    let a = [ChildVicinity::new(1, 1), ChildVicinity::new(1, 2)];
    let b = [ChildVicinity::new(0, 0), ChildVicinity::new(1, 1)];
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree.mount(viewport(delegate(a), &h, &v)).unwrap();
    frame(&mut tree);
    let ids = [1_u64, 2].map(|key| tree.element_with_key(&key.into()).unwrap());
    for positions in [a, b, a] {
        tree.update(root, viewport(delegate(positions), &h, &v))
            .unwrap();
        frame(&mut tree);
        for (index, cell) in positions.into_iter().enumerate() {
            let element = tree.element_with_key(&((index as u64 + 1).into())).unwrap();
            assert_eq!(element, ids[index]);
            let bounds = tree.element_bounds(element).unwrap();
            assert_eq!(
                bounds.origin,
                Offset::new(200.0 * cell.x_index as f32, 200.0 * cell.y_index as f32)
            );
            assert_eq!(bounds.size, Size::new(200.0, 200.0));
        }
        assert_ne!(ids[0], ids[1]);
    }
}

#[test]
fn a_fresh_delegate_keeps_the_keyed_editors_input_state_even_when_the_cell_moves() {
    let editing = TextEditingController::with_text("preserve draft");
    let delegate = |editor_cell| {
        let editing = editing.clone();
        TwoDimensionalChildDelegate::new(6, 6, move |vicinity| {
            Some(if vicinity == editor_cell {
                Widget::from(EditableText::new(editing.clone()).text_direction(TextDirection::Ltr))
                    .with_key(2_u64)
            } else if vicinity == ChildVicinity::new(0, 0) {
                Widget::box_(Size::new(200.0, 200.0), Color::WHITE).with_key(1_u64)
            } else {
                Widget::box_(Size::new(200.0, 200.0), Color::WHITE)
            })
        })
    };
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let original = ChildVicinity::new(1, 1);
    let root = tree.mount(viewport(delegate(original), &h, &v)).unwrap();
    frame(&mut tree);
    let element = tree.element_with_key(&2_u64.into()).unwrap();
    let client = tree.text_field_client_id(element).unwrap();
    let render = tree.render_id(element).unwrap();
    tree.set_focused(element, true, Instant::now()).unwrap();
    for cell in [original, ChildVicinity::new(2, 1), original] {
        tree.update(root, viewport(delegate(cell), &h, &v)).unwrap();
        frame(&mut tree);
        assert_eq!(tree.element_with_key(&2_u64.into()), Some(element));
        assert_eq!(tree.text_field_client_id(element), Some(client));
        assert_eq!(tree.render_id(element), Some(render));
        assert_eq!(
            tree.element_bounds(element).unwrap().origin,
            Offset::new(200.0 * cell.x_index as f32, 200.0)
        );
        assert_eq!(editing.value().text, "preserve draft");
    }
}

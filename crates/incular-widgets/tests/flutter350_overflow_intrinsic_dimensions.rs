//! Pinned RenderShiftedBox intrinsic contracts, distinct from dry or live layout.

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{RenderObjectId, WidgetTree};
use incular_widgets::{
    AspectRatio, FractionallySizedBox, OverflowBox, OverflowBoxFit, SizedBox, SizedOverflowBox,
};

fn ratio() -> AspectRatio {
    AspectRatio::new(2., SizedBox::builder().width(20.).height(10.).build())
}

fn dimensions(tree: &WidgetTree, id: RenderObjectId, cross: (f32, f32), expected: Size) {
    assert_eq!(tree.min_intrinsic_width(id, cross.1), Some(expected.width));
    assert_eq!(tree.max_intrinsic_width(id, cross.1), Some(expected.width));
    assert_eq!(
        tree.min_intrinsic_height(id, cross.0),
        Some(expected.height)
    );
    assert_eq!(
        tree.max_intrinsic_height(id, cross.0),
        Some(expected.height)
    );
}

const CROSS: (f32, f32) = (100., 80.);
const UNBOUNDED: (f32, f32) = (f32::INFINITY, f32::INFINITY);

#[test]
fn fixed_overflow_uses_requested_size_even_if_mounted_child_differs() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(SizedOverflowBox::new(Size::new(13., 19.), ratio()).into())
        .unwrap();
    let id = tree.render_id(root).unwrap();
    let before = tree.root_layout_size();
    for cross in [CROSS, UNBOUNDED] {
        dimensions(&tree, id, cross, Size::new(13., 19.));
    }
    assert_eq!(tree.root_layout_size(), before);
    tree.update(
        root,
        SizedOverflowBox::new(Size::new(17., 23.), ratio()).into(),
    )
    .unwrap();
    assert_eq!(tree.render_id(root), Some(id));
    dimensions(&tree, id, CROSS, Size::new(17., 23.));
    let bounds = Size::new(CROSS.0, CROSS.1);
    tree.layout(Constraints::tight(bounds)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(bounds));
    dimensions(&tree, id, CROSS, Size::new(17., 23.));
}

#[test]
fn overflow_passes_intrinsics_through_regardless_of_live_fit_and_caps() {
    let mut tree = WidgetTree::new();
    let configured = || OverflowBox::new(ratio()).max_width(25.).max_height(15.);
    let root = tree.mount(configured().into()).unwrap();
    let id = tree.render_id(root).unwrap();
    dimensions(&tree, id, CROSS, Size::new(160., 50.));
    tree.update(root, configured().fit(OverflowBoxFit::DeferToChild).into())
        .unwrap();
    dimensions(&tree, id, CROSS, Size::new(160., 50.));
    tree.layout(Constraints::at_most(CROSS.0, CROSS.1)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(25., 12.5)));
    tree.update(root, OverflowBox::empty().into()).unwrap();
    dimensions(&tree, id, CROSS, Size::ZERO);
}

#[test]
fn fractional_intrinsics_scale_the_cross_axis_and_divide_the_main_axis() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            FractionallySizedBox::new(ratio())
                .width_factor(0.5)
                .height_factor(0.25)
                .into(),
        )
        .unwrap();
    let id = tree.render_id(root).unwrap();
    let before = tree.root_layout_size();
    dimensions(&tree, id, CROSS, Size::new(80., 100.));
    dimensions(&tree, id, UNBOUNDED, Size::new(40., 40.));
    assert_eq!(tree.root_layout_size(), before);
    tree.update(
        root,
        FractionallySizedBox::new(ratio()).width_factor(0.5).into(),
    )
    .unwrap();
    dimensions(&tree, id, CROSS, Size::new(320., 25.));
    tree.update(root, FractionallySizedBox::empty().width_factor(0.5).into())
        .unwrap();
    dimensions(&tree, id, CROSS, Size::ZERO);
}

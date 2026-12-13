//! A global-keyed sliver child can leave and re-enter its viewport's
//! materialized range repeatedly, as Flutter's
//! `RenderSliverMultiBoxAdaptor` remove/create cycles do, without leaking
//! its global key, its viewport attachment, or tree invariants.

use incular_config::Constraints;
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{
    Center, CustomScrollView, Directionality, GlobalKey, SizedBox, Sliver, SliverList, Text,
    TextDirection, Widget,
};

#[test]
fn a_global_keyed_sliver_child_can_be_removed_and_created_repeatedly() {
    let key = GlobalKey::new();
    let lookup = Key::Global(key);
    let controller = ScrollController::new();
    let mut rows = vec![Widget::from(Text::new("child")).with_key(key)];
    rows.extend((0..20).map(|_| Widget::from(SizedBox::new().height(100.))));
    let slivers: [Box<dyn Sliver>; 1] = [Box::new(SliverList::list(rows))];
    let scroll = CustomScrollView::new(slivers).controller(controller.clone());
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().height(100.).child(scroll)),
    );

    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    let original = tree.element_with_key(&lookup).unwrap();
    let attachment = controller.attachment_id().unwrap();
    for _ in 0..2 {
        assert!(controller.jump_to(1500.));
        tree.layout(bounds).unwrap();
        assert!(tree.element_with_key(&lookup).is_none());
        assert_eq!(tree.global_key_count(), 0);

        assert!(controller.jump_to(0.));
        tree.layout(bounds).unwrap();
        let active = tree.element_with_key(&lookup).unwrap();
        assert_ne!(active, original);
        assert!(tree.render_id(active).is_some());
        assert_eq!(tree.global_key_count(), 1);
        assert_eq!(controller.attachment_id(), Some(attachment));
        tree.verify_invariants().unwrap();
    }
}

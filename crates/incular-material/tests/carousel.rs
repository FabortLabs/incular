//! `CarouselView`: where Flutter's `_RenderSliverFixedExtentCarousel` puts the
//! items of an 800 wide viewport.

use incular_config::{Constraints, EdgeInsets};
use incular_core::Size;
use incular_material::*;
use incular_widgets::{
    Directionality, SizedBox, TextDirection, Widget,
    internal::{ElementId, WidgetTree},
};

struct Host {
    tree: WidgetTree,
    controller: CarouselController,
}

impl Host {
    fn new(
        direction: TextDirection,
        configure: impl FnOnce(CarouselView) -> CarouselView,
    ) -> (Self, ElementId) {
        let controller = CarouselController::new();
        let items = (0..8).map(|index| Widget::from(SizedBox::expand()).with_key(index as u64));
        let view = CarouselView::new(300., items)
            .padding(EdgeInsets::zero())
            .controller(controller.clone());
        let mut tree = WidgetTree::new();
        let root = Theme::new(
            ThemeData::light(),
            Directionality::new(direction, configure(view)),
        );
        let root = tree.mount(root.into()).expect("mounts");
        let mut host = Self { tree, controller };
        host.layout();
        (host, root)
    }

    fn layout(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(800., 200.)))
            .expect("lays out");
    }

    fn scroll_to(&mut self, offset: f32) {
        self.controller.scroll_controller().jump_to(offset);
        self.layout();
    }

    /// The left and right edges of an item on the screen.
    fn item(&self, index: u64) -> (f32, f32) {
        let element = self.tree.element_with_key(&index.into()).expect("is built");
        let bounds = self.tree.element_bounds(element).expect("is laid out");
        (
            bounds.origin.x.round(),
            (bounds.origin.x + bounds.size.width).round(),
        )
    }

    fn items(&self, indexes: std::ops::RangeInclusive<u64>) -> Vec<(f32, f32)> {
        indexes.map(|index| self.item(index)).collect()
    }
}

#[test]
fn the_items_at_the_edges_shrink_before_they_leave() {
    let (mut host, _) = Host::new(TextDirection::Ltr, |view| view);
    assert_eq!(host.items(0..=2), [(0., 300.), (300., 600.), (600., 800.)]);

    host.scroll_to(50.);
    assert_eq!(host.items(0..=2), [(0., 250.), (250., 550.), (550., 800.)]);

    // As small as the space the last item had: from here on it moves.
    host.scroll_to(150.);
    assert_eq!(
        host.items(0..=3),
        [(-50., 150.), (150., 450.), (450., 750.), (750., 950.)]
    );
}

#[test]
fn no_item_gets_smaller_than_the_shrink_extent() {
    let (mut host, _) = Host::new(TextDirection::Ltr, |view| view.shrink_extent(270.));
    host.scroll_to(50.);
    assert_eq!(
        host.items(0..=2),
        [(-20., 250.), (250., 550.), (550., 820.)]
    );
}

#[test]
fn items_shrink_towards_the_right_edge_in_right_to_left_text() {
    let (mut host, _) = Host::new(TextDirection::Rtl, |view| view);
    host.scroll_to(50.);
    assert_eq!(host.items(0..=2), [(550., 800.), (250., 550.), (0., 250.)]);
}

#[test]
fn an_item_is_never_wider_than_the_viewport() {
    let controller = CarouselController::new();
    let (mut host, _) = Host::new(TextDirection::Ltr, |_| {
        let items = (0..3).map(|index| Widget::from(SizedBox::expand()).with_key(index as u64));
        CarouselView::new(2_000., items)
            .padding(EdgeInsets::zero())
            .controller(controller.clone())
    });
    assert_eq!(host.item(0), (0., 800.));
    assert!(controller.jump_to_item(1));
    host.layout();
    assert_eq!(host.item(1), (0., 800.));
}

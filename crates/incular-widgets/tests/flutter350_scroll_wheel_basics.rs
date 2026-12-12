//! Flutter 3.50.0 widgets/scrollable_test.dart: pointer signals and area transitions.

use incular_config::{Constraints, TargetPlatform};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_widgets::{
    Align, Alignment, CustomScrollView, Directionality, Placeholder, RawPointerEvent,
    ScrollBehavior, ScrollConfiguration, ScrollController, ScrollPhysics, Scrollable,
    SingleChildScrollView, SizedBox, Sliver, SliverToBoxAdapter, TextDirection, Widget,
    internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const CENTER: Offset = Offset::new(400., 300.);

fn wheel(tree: &mut WidgetTree, delta: Offset) -> bool {
    let mut event = RawPointerEvent::new(
        1,
        1,
        PointerDeviceKind::Mouse,
        0,
        CENTER,
        PointerPhase::Move,
        Instant::now(),
    );
    event.scroll_delta = delta;
    tree.scroll_signal_at(event, false)
}

fn mount_fuchsia(reverse: bool, enabled: bool) -> (WidgetTree, ScrollController) {
    let controller = ScrollController::new();
    let sliver: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.)));
    let mut scroll = CustomScrollView::new([sliver])
        .controller(controller.clone())
        .reverse(reverse);
    if !enabled {
        scroll = scroll.physics(ScrollPhysics::clamping().never_scrollable());
    }
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(scroll)
                .behavior(ScrollBehavior::new().platform(TargetPlatform::Fuchsia)),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    (tree, controller)
}

#[test]
fn fuchsia_mouse_wheel_moves_without_overscrolling() {
    let (mut tree, controller) = mount_fuchsia(false, true);
    assert_eq!(controller.offset(), 0.);
    assert!(wheel(&mut tree, Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 20.);
    assert!(wheel(&mut tree, Offset::new(0., -30.)));
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn disabled_physics_ignores_a_mouse_wheel_even_when_content_overflows() {
    let (mut tree, controller) = mount_fuchsia(false, false);
    assert!(controller.max_offset() > 0.);
    assert!(!wheel(&mut tree, Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn reversed_axis_negates_the_logical_wheel_delta() {
    let (mut tree, controller) = mount_fuchsia(true, true);
    assert!(wheel(&mut tree, Offset::new(0., -20.)));
    assert_eq!(controller.offset(), 20.);
}

#[test]
fn a_zero_wheel_event_is_safe_after_the_existing_view_no_longer_needs_to_scroll() {
    let controller = ScrollController::new();
    let build = |height| -> Widget {
        Directionality::new(
            TextDirection::Ltr,
            Align::new(
                Alignment::CENTER,
                SizedBox::new().width(f32::INFINITY).height(height).child(
                    SingleChildScrollView::new(SizedBox::new().width(f32::INFINITY).height(300.))
                        .controller(controller.clone()),
                ),
            ),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(200.)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(controller.offset(), 0.);
    assert!(controller.jump_to(100.));
    assert_eq!(controller.offset(), 100.);
    tree.update(root, build(300.)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 0.);
    assert!(!wheel(&mut tree, Offset::ZERO));
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn a_scrollable_viewport_can_lay_out_and_paint_at_zero_area() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Align::new(
                Alignment::CENTER,
                SizedBox::shrink().child(Scrollable::new(|_| Placeholder::new())),
            ),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let _ = tree.paint();
    let directionality = tree.root().unwrap();
    let align = tree.children(directionality).unwrap()[0];
    let zero_box = tree.children(align).unwrap()[0];
    let viewport = tree.children(zero_box).unwrap()[0];
    assert_eq!(
        tree.render_id(viewport)
            .and_then(|render| tree.render_size(render)),
        Some(Size::ZERO)
    );
}

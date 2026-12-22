use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{AxisDirection, Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size, Transform};
use incular_gestures::PointerEvent;
use incular_rendering::{Brush, PaintCommand};
use incular_widgets::{
    CustomScrollView, Directionality, GlowingOverscrollIndicator, NotificationListener,
    OverscrollIndicatorNotification, ScrollBehavior, ScrollConfiguration, ScrollController,
    ScrollPhysics, SizedBox, Sliver, SliverToBoxAdapter, StretchingOverscrollIndicator, Widget,
    internal::{ElementId, RenderKind, WidgetTree},
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn scroll(controller: ScrollController, height: f32) -> CustomScrollView {
    let row = Box::new(SliverToBoxAdapter::new(SizedBox::new().height(height))) as Box<dyn Sliver>;
    CustomScrollView::new([row]).controller(controller)
}

fn habitat(body: impl Into<Widget>, platform_indicator: bool) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(body).behavior(
            ScrollBehavior::new()
                .platform(TargetPlatform::Android)
                .overscroll(platform_indicator),
        ),
    )
    .into()
}

struct Scene {
    tree: WidgetTree,
    base: Instant,
    now: u64,
    pointer: u64,
}

impl Scene {
    fn new(widget: Widget) -> Self {
        let mut tree = WidgetTree::new();
        tree.mount(widget).unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        Self {
            tree,
            base: Instant::now(),
            now: 0,
            pointer: 0,
        }
    }

    fn send(&mut self, phase: PointerPhase, position: Offset) {
        if phase == PointerPhase::Down {
            self.pointer += 1;
        }
        self.tree.dispatch_gesture(PointerEvent {
            pointer: self.pointer,
            position,
            phase,
            time: self.base + Duration::from_millis(self.now),
        });
    }

    fn pump(&mut self, elapsed: u64) {
        self.now += elapsed;
        self.tree
            .update_compositor(self.base + Duration::from_millis(self.now))
            .unwrap();
        self.tree.layout(Constraints::tight(SIZE)).unwrap();
    }

    fn pump_fling(&mut self, elapsed: u64) {
        self.tree
            .pump_scroll_flings(self.base + Duration::from_millis(self.now + elapsed), false);
        self.pump(elapsed);
    }

    fn slow_drag(&mut self, mut position: Offset, delta: Offset) {
        self.send(PointerPhase::Down, position);
        for _ in 0..10 {
            position = position + delta;
            self.send(PointerPhase::Move, position);
            self.pump(20);
        }
        self.send(PointerPhase::Up, position);
    }

    fn move_once(&mut self, start: Offset, offset: Offset) {
        self.send(PointerPhase::Down, start);
        self.send(PointerPhase::Move, start + offset);
        self.send(PointerPhase::Up, start + offset);
        self.pump(0);
    }

    fn glows(&mut self) -> Vec<(f32, Transform, Color)> {
        let mut transforms = vec![Transform::IDENTITY];
        let mut fills = Vec::new();
        for command in self.tree.paint().expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    transforms.push(transforms.last().copied().unwrap().then(*transform));
                }
                PaintCommand::PopTransform => {
                    transforms.pop();
                }
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(color),
                    ..
                } => {
                    let bounds = path.tight_bounds().unwrap();
                    fills.push((
                        bounds.origin.x + bounds.size.width * 0.5,
                        *transforms.last().unwrap(),
                        *color,
                    ));
                }
                _ => {}
            }
        }
        assert_eq!(transforms.len(), 1);
        fills
    }
}

#[test]
fn leading_and_trailing_offsets_move_inward_then_follow_content() {
    for leading in [true, false] {
        let controller = ScrollController::new();
        let confirmed = Rc::new(RefCell::new(Vec::new()));
        let root = NotificationListener::new(scroll(controller.clone(), 2000.))
            .on::<OverscrollIndicatorNotification>({
            let confirmed = confirmed.clone();
            move |event| {
                confirmed.borrow_mut().push(event.leading);
                if event.leading == leading {
                    event.set_paint_offset(50.);
                }
                false
            }
        });
        let mut scene = Scene::new(habitat(root, true));
        if !leading {
            assert!(controller.jump_to(1400.));
            scene.pump(0);
        }
        let sign = if leading { 1. } else { -1. };
        scene.slow_drag(Offset::new(200., 200.), Offset::new(0., sign * 5.));
        assert_eq!(*confirmed.borrow(), [leading; 10]);
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        let (_, glow, _) = glows[0];
        assert_eq!(
            glow.translation_offset().y,
            if leading { 50. } else { 550. }
        );
        assert_eq!(glow.coefficients()[3].signum(), f64::from(sign));

        scene.move_once(Offset::new(200., 200.), Offset::new(0., -sign * 30.));
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        assert_eq!(
            glows[0].1.translation_offset().y,
            if leading { 20. } else { 580. }
        );
        assert_eq!(*confirmed.borrow(), [leading; 10]);
        for amount in [20., 10.] {
            scene.move_once(Offset::new(200., 200.), Offset::new(0., -sign * amount));
            let glows = scene.glows();
            assert_eq!(glows.len(), 1);
            assert_eq!(
                glows[0].1.translation_offset().y,
                if leading { 0. } else { SIZE.height }
            );
        }
    }
}

#[test]
fn consecutive_drags_retarget_the_circle_to_the_actual_cross_axis_position() {
    let mut scene = Scene::new(habitat(scroll(ScrollController::new(), 2000.), true));
    for x in [400., 100., 700.] {
        scene.slow_drag(Offset::new(x, 200.), Offset::new(0., 10.));
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        let center = glows[0].0;
        if x == 400. {
            assert_eq!(center, 400.);
        } else {
            assert_eq!(center < 400., x < 400.);
        }
    }
    scene.pump(1000);
    scene.pump(1000);
    assert!(scene.glows().is_empty());
}

#[test]
fn the_circle_follows_a_diagonal_drag_without_waiting_for_the_next_drag() {
    let mut scene = Scene::new(habitat(scroll(ScrollController::new(), 2000.), true));
    let mut position = Offset::new(300., 200.);
    scene.send(PointerPhase::Down, position);
    position = position + Offset::new(0., 10.);
    scene.send(PointerPhase::Move, position);
    scene.pump(20);
    let mut previous = 0.;
    for _ in 0..10 {
        position = position + Offset::new(50., 50.);
        scene.send(PointerPhase::Move, position);
        scene.pump(20);
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        let center = glows[0].0;
        assert!(
            center > previous,
            "glow center {center} did not follow {previous}"
        );
        previous = center;
    }
    scene.send(PointerPhase::Up, position);
    scene.pump(1000);
    scene.pump(1000);
    assert!(scene.glows().is_empty());
}

#[test]
fn a_horizontal_indicator_ignores_vertical_notifications() {
    let vertical = scroll(ScrollController::new(), 20.).physics(ScrollPhysics::ALWAYS_SCROLLABLE);
    let mut scene = Scene::new(habitat(
        GlowingOverscrollIndicator::new(
            AxisDirection::Right,
            Color::rgba(0, 0, 255, 255),
            vertical,
        ),
        false,
    ));
    for dy in [5., -5.] {
        scene.slow_drag(Offset::new(200., 200.), Offset::new(0., dy));
        assert!(scene.glows().is_empty());
    }
}

fn viewport(tree: &WidgetTree, root: ElementId) -> Option<ElementId> {
    if matches!(
        tree.render_id(root)
            .and_then(|id| tree.render_object_kind(id)),
        Some(RenderKind::SliverViewport { .. })
    ) {
        return Some(root);
    }
    tree.children(root)?
        .iter()
        .find_map(|&child| viewport(tree, child))
}

#[test]
fn listeners_can_veto_explicit_stretch_and_default_glow_before_the_effect() {
    for stretch in [false, true] {
        let confirmations = Rc::new(RefCell::new(Vec::new()));
        let view = scroll(ScrollController::new(), 2000.);
        let child = if stretch {
            Widget::from(StretchingOverscrollIndicator::new(
                AxisDirection::Down,
                view,
            ))
        } else {
            Widget::from(view)
        };
        let root = NotificationListener::new(child).on::<OverscrollIndicatorNotification>({
            let confirmations = confirmations.clone();
            move |event| {
                confirmations.borrow_mut().push(event.leading);
                event.disallow_indicator();
                assert!(!event.accepted());
                false
            }
        });
        let mut scene = Scene::new(habitat(root, !stretch));
        scene.slow_drag(Offset::new(200., 200.), Offset::new(0., 10.));
        assert_eq!(*confirmations.borrow(), [true; 10]);
        assert!(scene.glows().is_empty());
        let viewport = viewport(&scene.tree, scene.tree.root().unwrap()).unwrap();
        assert_eq!(scene.tree.element_bounds(viewport).unwrap().size, SIZE);
    }
}

#[test]
fn explicit_glow_replaces_the_configured_colors_alpha() {
    let mut results = Vec::new();
    for alpha in [255, 13] {
        let mut scene = Scene::new(habitat(
            GlowingOverscrollIndicator::new(
                AxisDirection::Down,
                Color::rgba(12, 34, 56, alpha),
                scroll(ScrollController::new(), 2000.),
            ),
            false,
        ));
        scene.slow_drag(Offset::new(400., 200.), Offset::new(0., 10.));
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        results.push(glows[0].2);
    }
    assert_eq!(results[0], results[1]);
    assert!(results[0].alpha > 13);
}

#[test]
fn a_downward_pull_glows_at_the_same_physical_edge_when_the_view_reverses() {
    for reverse in [false, true] {
        let observer = Rc::new(RefCell::new(Vec::new()));
        let view = scroll(ScrollController::new(), 20.)
            .physics(ScrollPhysics::ALWAYS_SCROLLABLE)
            .reverse(reverse);
        let view = NotificationListener::new(view).on::<OverscrollIndicatorNotification>({
            let observer = observer.clone();
            move |event| {
                observer.borrow_mut().push(event.leading);
                false
            }
        });
        let mut scene = Scene::new(habitat(view, true));
        scene.slow_drag(Offset::new(200., 200.), Offset::new(0., 5.));
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        assert_eq!(glows[0].1.translation_offset().y, 0.);
        assert!(glows[0].1.coefficients()[3] > 0.);
        assert_eq!(*observer.borrow(), [!reverse; 10]);
        scene.pump(1000);
        scene.pump(1000);
        assert!(scene.glows().is_empty());
    }
}

#[test]
fn opposite_pulls_keep_independent_glows_on_both_axes_until_recency_expires() {
    use incular_config::Axis;
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let view = scroll(ScrollController::new(), 20.)
            .physics(ScrollPhysics::ALWAYS_SCROLLABLE)
            .scroll_direction(axis);
        let mut scene = Scene::new(habitat(view, true));
        let delta = if axis == Axis::Horizontal {
            Offset::new(5., 0.)
        } else {
            Offset::new(0., 5.)
        };
        let start = Offset::new(200., 200.);
        scene.slow_drag(start, delta);
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        assert_eq!(glows[0].1.translation_offset(), Offset::ZERO);
        if axis == Axis::Horizontal {
            assert!((glows[0].1.coefficients()[0]).abs() < 1e-6);
            assert!((glows[0].1.coefficients()[1] - 1.).abs() < 1e-6);
        }
        scene.slow_drag(start, Offset::new(-delta.x, -delta.y));
        let glows = scene.glows();
        assert_eq!(glows.len(), 2);
        assert_eq!(glows[0].1.translation_offset(), Offset::ZERO);
        let expected = if axis == Axis::Horizontal {
            Offset::new(SIZE.width, 0.)
        } else {
            Offset::new(0., SIZE.height)
        };
        assert_eq!(glows[1].1.translation_offset(), expected);
        if axis == Axis::Horizontal {
            assert!((glows[1].1.coefficients()[0]).abs() < 1e-6);
            assert!((glows[1].1.coefficients()[1] - 1.).abs() < 1e-6);
        }
        scene.pump(1000);
        scene.pump(1000);
        assert!(scene.glows().is_empty());
    }
}

#[test]
fn a_depth_one_predicate_can_add_an_outer_glow_to_the_inner_platform_glow() {
    use incular_config::Axis;
    use incular_widgets::SingleChildScrollView;
    let inner = scroll(ScrollController::new(), 2000.);
    let horizontal = SingleChildScrollView::new(SizedBox::new().width(600.).child(inner))
        .scroll_direction(Axis::Horizontal);
    let outer = GlowingOverscrollIndicator::new(
        AxisDirection::Down,
        Color::rgba(255, 255, 255, 13),
        horizontal,
    )
    .notification_predicate(|note| note.depth == 1);
    let mut scene = Scene::new(habitat(outer, true));
    scene.slow_drag(Offset::new(200., 200.), Offset::new(0., 5.));
    assert_eq!(scene.glows().len(), 2);
}

#[test]
fn changing_color_and_reverse_keeps_the_view_and_reconfigures_its_glow() {
    use incular_config::Axis;
    let controller = ScrollController::new();
    let view = |reverse, color| {
        Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(
                scroll(controller.clone(), 20.)
                    .scroll_direction(Axis::Horizontal)
                    .physics(ScrollPhysics::ALWAYS_SCROLLABLE)
                    .reverse(reverse),
            )
            .behavior(
                ScrollBehavior::new()
                    .platform(TargetPlatform::Android)
                    .glow_color(color),
            ),
        )
        .into()
    };
    let green = Color::rgba(0, 255, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut scene = Scene::new(view(true, green));
    let root = scene.tree.root().unwrap();
    let old = viewport(&scene.tree, root).unwrap();
    for (index, color) in [green, blue].into_iter().enumerate() {
        if index == 1 {
            scene.tree.update(root, view(false, color)).unwrap();
            scene.pump(0);
            assert_eq!(viewport(&scene.tree, root), Some(old));
        }
        scene.slow_drag(Offset::new(200., 200.), Offset::new(5., 0.));
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        assert_eq!(
            glows[0].2,
            Color::rgba(color.red, color.green, color.blue, 10)
        );
        assert!((glows[0].1.coefficients()[1] - 1.).abs() < 1e-6);
        scene.pump(1000);
        scene.pump(1000);
        assert!(scene.glows().is_empty());
    }
}

#[test]
fn a_large_pull_inside_a_nested_page_view_settles_without_disposing_the_list() {
    use incular_widgets::{ListView, PageView};
    let list = Widget::from(ListView::new([Widget::box_(
        Size::new(2000., 2000.),
        Color::rgba(0, 255, 0, 255),
    )]))
    .with_key("nested list");
    let mut scene = Scene::new(habitat(PageView::new([list]), true));
    let original = scene.tree.element_with_key(&"nested list".into()).unwrap();
    scene.move_once(Offset::new(100., 100.), Offset::new(0., 2000.));
    for _ in 0..120 {
        scene.pump(16);
    }
    assert_eq!(
        scene.tree.element_with_key(&"nested list".into()),
        Some(original)
    );
    assert!(scene.glows().is_empty());
}

#[test]
fn centered_slivers_glow_at_the_content_edge_before_and_after_setting_an_inset() {
    use incular_core::Rect;
    use incular_widgets::SliverList;
    for paint_offset in [0., 50.] {
        let controller = ScrollController::new();
        let before = SliverList::builder(2, |index| {
            Widget::from(SizedBox::new().height(14.)).with_key(if index == 1 {
                "before 1"
            } else {
                "before 0"
            })
        });
        let after =
            SliverList::builder(5, |_| SizedBox::new().height(14.)).with_key("center sliver");
        let slivers: [Box<dyn Sliver>; 2] = [Box::new(before), Box::new(after)];
        let view = CustomScrollView::new(slivers)
            .center_key("center sliver")
            .controller(controller.clone())
            .physics(ScrollPhysics::ALWAYS_SCROLLABLE);
        let view =
            NotificationListener::new(view).on::<OverscrollIndicatorNotification>(move |note| {
                if note.leading {
                    note.set_paint_offset(paint_offset);
                }
                false
            });
        let mut scene = Scene::new(habitat(view, true));
        let visible = |tree: &WidgetTree| {
            tree.element_with_key(&"before 1".into())
                .and_then(|id| tree.element_bounds(id))
                .is_some_and(|bounds| bounds.intersects(Rect::from_origin_size(Offset::ZERO, SIZE)))
        };
        assert!(!visible(&scene.tree));
        let step = if paint_offset == 0. { 300. } else { 5. };
        scene.slow_drag(Offset::new(200., 200.), Offset::new(0., step));
        assert!(visible(&scene.tree));
        assert!(controller.offset() < 0.);
        let glows = scene.glows();
        assert_eq!(glows.len(), 1);
        assert_eq!(glows[0].1.translation_offset().y, paint_offset);
    }
}

fn stretch_fixture(
    horizontal: bool,
    enabled: bool,
    count: usize,
    extent: f32,
) -> impl Into<Widget> {
    use incular_config::Axis;
    use incular_widgets::SliverList;
    let axis = if horizontal {
        Axis::Horizontal
    } else {
        Axis::Vertical
    };
    let builder = SliverList::builder(count, move |index| {
        let child = if horizontal {
            SizedBox::new().width(extent)
        } else {
            SizedBox::new().height(extent)
        };
        let child = Widget::from(child);
        if index == 1 {
            child.with_key("stretch measured row")
        } else {
            child
        }
    });
    let slivers: [Box<dyn Sliver>; 1] = [Box::new(builder)];
    let scroll = CustomScrollView::new(slivers)
        .scroll_direction(axis)
        .physics(ScrollPhysics::ALWAYS_SCROLLABLE);
    let direction = if enabled == horizontal {
        AxisDirection::Right
    } else {
        AxisDirection::Down
    };
    StretchingOverscrollIndicator::new(direction, scroll)
}

fn stretch_row_center(scene: &Scene) -> Offset {
    let id = scene
        .tree
        .element_with_key(&"stretch measured row".into())
        .unwrap();
    let bounds = scene.tree.element_bounds(id).unwrap();
    bounds.origin + Offset::new(bounds.size.width * 0.5, bounds.size.height * 0.5)
}

fn stretch_filter(scene: &mut Scene) -> bool {
    scene
        .tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .any(|op| matches!(op, PaintCommand::PushMatrixFilter { .. }))
}

#[test]
fn stretch_ignores_wrong_axis_and_veto_without_changing_child_geometry() {
    for align in [false, true] {
        let offers = Rc::new(RefCell::new(0));
        let fixture = stretch_fixture(false, align, 3, 250.);
        let rig = NotificationListener::new(fixture).on::<OverscrollIndicatorNotification>({
            let offers = offers.clone();
            move |note| {
                *offers.borrow_mut() += 1;
                note.disallow_indicator();
                false
            }
        });
        let mut scene = Scene::new(habitat(rig, false));
        let initial = stretch_row_center(&scene);
        assert_eq!(initial.y, 375.);
        scene.send(PointerPhase::Down, Offset::new(400., 300.));
        scene.send(PointerPhase::Move, Offset::new(400., 500.));
        scene.pump(16);
        assert_eq!(stretch_row_center(&scene), initial);
        assert!(!stretch_filter(&mut scene));
        assert_eq!(*offers.borrow(), usize::from(align));
        scene.send(PointerPhase::Up, Offset::new(400., 500.));
        scene.pump(1000);
        scene.pump(1000);
        assert_eq!(stretch_row_center(&scene), initial);
    }
}

#[test]
fn stretch_uses_matrix_filter_only_while_the_independent_transform_is_active() {
    // Flutter's fallback puts medium filtering on the stretched frame only.
    let fixture = stretch_fixture(true, true, 3, 300.);
    let mut scene = Scene::new(habitat(fixture, false));
    assert!(!stretch_filter(&mut scene));
    let initial = stretch_row_center(&scene);
    scene.send(PointerPhase::Down, Offset::new(400., 300.));
    scene.send(PointerPhase::Move, Offset::new(600., 300.));
    scene.pump(16);
    assert!(stretch_row_center(&scene).x > initial.x);
    assert!(stretch_filter(&mut scene));
    scene.send(PointerPhase::Up, Offset::new(600., 300.));
    scene.pump(1000);
    scene.pump(1000);
    assert!(!stretch_filter(&mut scene));
}

#[test]
fn enormous_pull_is_clamped_to_the_same_flutter_maximum_extent() {
    let fixture = stretch_fixture(false, true, 20, 34.);
    let mut scene = Scene::new(habitat(fixture, false));
    assert_eq!(stretch_row_center(&scene).y, 51.);
    scene.send(PointerPhase::Down, Offset::new(400., 51.));
    for distance in [610., 1000.] {
        scene.send(PointerPhase::Move, Offset::new(400., 51. + distance));
        scene.pump(16);
        assert!((stretch_row_center(&scene).y - 52.631784).abs() < 0.00002);
    }
}

#[test]
fn stretch_geometry_tracks_start_and_end_in_all_reverse_and_rtl_combinations() {
    use incular_config::Axis;
    use incular_widgets::SliverList;

    let keys = [
        "first stretch row",
        "second stretch row",
        "third stretch row",
    ];
    for (horizontal, reverse, rtl) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
        (true, false, true),
    ] {
        let axis = if horizontal {
            Axis::Horizontal
        } else {
            Axis::Vertical
        };
        let far_start = reverse ^ (horizontal && rtl);
        let direction = match (horizontal, far_start) {
            (false, false) => AxisDirection::Down,
            (false, true) => AxisDirection::Up,
            (true, false) => AxisDirection::Right,
            (true, true) => AxisDirection::Left,
        };
        let window = if horizontal { SIZE.width } else { SIZE.height };
        let extent = if horizontal { 300. } else { 250. };
        let controller = ScrollController::new();
        let sliver = SliverList::builder(3, move |index| {
            let size = if horizontal {
                Size::new(extent, SIZE.height)
            } else {
                Size::new(SIZE.width, extent)
            };
            let color = [
                Color::rgba(255, 0, 0, 208),
                Color::rgba(255, 255, 0, 255),
                Color::rgba(98, 0, 234, 255),
            ][index];
            Widget::box_(size, color).with_key(keys[index])
        });
        let slivers: [Box<dyn Sliver>; 1] = [Box::new(sliver)];
        let view = CustomScrollView::new(slivers)
            .scroll_direction(axis)
            .reverse(reverse)
            .controller(controller.clone());
        let tree = Directionality::new(
            if rtl {
                TextDirection::Rtl
            } else {
                TextDirection::Ltr
            },
            ScrollConfiguration::new(StretchingOverscrollIndicator::new(direction, view))
                .behavior(ScrollBehavior::new().overscroll(false)),
        );
        let mut scene = Scene::new(tree.into());
        let read = |scene: &Scene| {
            keys.map(|key| {
                let id = scene
                    .tree
                    .element_with_key(&key.into())
                    .expect("laid out stretch row");
                let bounds = scene.tree.element_bounds(id).expect("visual row bounds");
                if horizontal {
                    bounds.origin.x
                } else {
                    bounds.origin.y
                }
            })
        };
        for end in [false, true] {
            let offset = if end { 3. * extent - window } else { 0. };
            if end {
                assert!(controller.jump_to(offset));
                scene.pump(0);
            }
            let ordinary = [0., 1., 2.].map(|index| {
                if far_start {
                    window - (index + 1.) * extent + offset
                } else {
                    index * extent - offset
                }
            });
            assert_eq!(
                read(&scene),
                ordinary,
                "rest ({horizontal}, {reverse}, {rtl}, {end})"
            );
            let far_edge = far_start ^ end;
            let start = Offset::new(400., 300.);
            let amount = if far_edge { -200. } else { 200. };
            let delta = if horizontal {
                Offset::new(amount, 0.)
            } else {
                Offset::new(0., amount)
            };
            scene.send(PointerPhase::Down, start);
            scene.send(PointerPhase::Move, start + delta);
            scene.pump(16);

            let distance = 200. / window;
            let factor = 1.
                + 0.016 * distance
                + 0.016 * (1. - (-distance * (std::f32::consts::E / 0.33)).exp());
            let pivot = if far_edge { window } else { 0. };
            let expected = ordinary.map(|x| pivot + (x - pivot) * factor);
            let observed = read(&scene);
            for (painted, wanted) in observed.into_iter().zip(expected) {
                assert!(
                    (painted - wanted).abs() < 0.000_2,
                    "paint ({horizontal}, {reverse}, {rtl}, {end}): {observed:?}, wanted {expected:?}"
                );
            }
            assert!(stretch_filter(&mut scene));
            assert_eq!(controller.offset(), offset);

            scene.send(PointerPhase::Up, start + delta);
            scene.pump(16);
            scene.pump(1000);
            scene.pump(1000);
            assert_eq!(read(&scene), ordinary);
            assert!(!stretch_filter(&mut scene));
        }
    }
}

#[test]
fn stretch_clip_is_active_only_when_shorter_than_the_nearest_media_query() {
    use incular_config::{Clip, RuntimeEnvironment};
    use incular_widgets::{Column, ListView, MediaQuery, Opacity};
    fn first_clip(tree: &WidgetTree, root: ElementId) -> Option<Clip> {
        if let Some(RenderKind::ClipRect { clip_behavior, .. }) = tree
            .render_id(root)
            .and_then(|id| tree.render_object_kind(id))
        {
            return Some(*clip_behavior);
        }
        tree.children(root)?
            .iter()
            .find_map(|&child| first_clip(tree, child))
    }
    for (media_height, requested, active_clip) in [
        (600., Clip::HardEdge, Clip::HardEdge),
        (600., Clip::None, Clip::None),
        (300., Clip::HardEdge, Clip::None),
    ] {
        let rows = (0..20).map(|_| Widget::box_(Size::new(800., 34.), Color::BLACK));
        let stretch = StretchingOverscrollIndicator::new(
            AxisDirection::Down,
            SizedBox::new()
                .height(300.)
                .child(ListView::new(rows.collect::<Vec<_>>())),
        )
        .clip_behavior(requested);
        let marker = Opacity::new(
            0.5,
            Widget::box_(Size::new(800., 100.), Color::rgba(255, 0, 0, 208)),
        );
        let child = Column::new([Widget::from(stretch), Widget::from(marker)]);
        let media = MediaQuery::new(
            RuntimeEnvironment {
                viewport: Size::new(800., media_height),
                ..Default::default()
            },
            child,
        );
        let mut scene = Scene::new(habitat(media, false));
        let root = scene.tree.root().unwrap();
        assert_eq!(first_clip(&scene.tree, root), Some(Clip::None));
        scene.send(PointerPhase::Down, Offset::new(400., 51.));
        scene.send(PointerPhase::Move, Offset::new(400., 251.));
        scene.pump(16);
        assert!(stretch_filter(&mut scene));
        assert_eq!(first_clip(&scene.tree, root), Some(active_clip));
        scene.send(PointerPhase::Up, Offset::new(400., 251.));
        scene.pump(1000);
        scene.pump(1000);
        assert_eq!(first_clip(&scene.tree, root), Some(Clip::None));
    }
}

#[test]
fn veto_at_a_boundary_prevents_any_asynchronous_stretch_from_the_fling() {
    use std::cell::Cell;
    let controller = ScrollController::new();
    let calls = Rc::new(Cell::new(0));
    let stretch =
        StretchingOverscrollIndicator::new(AxisDirection::Down, scroll(controller.clone(), 750.));
    let listen = NotificationListener::new(stretch).on::<OverscrollIndicatorNotification>({
        let calls = calls.clone();
        move |note| {
            assert!(!note.leading);
            calls.set(calls.get() + 1);
            note.disallow_indicator();
            false
        }
    });
    let mut scene = Scene::new(habitat(listen, false));
    assert!(controller.jump_to(150.));
    scene.pump(0);
    scene.move_once(Offset::new(400., 300.), Offset::new(0., -5000.));
    controller.request_ballistic(5000., ScrollPhysics::CLAMPING);
    scene.pump_fling(0);
    scene.pump_fling(16);
    assert!(!controller.has_pending_ballistic());
    assert_eq!(calls.get(), 1);
    let port = viewport(&scene.tree, scene.tree.root().unwrap()).unwrap();
    assert_eq!(scene.tree.element_bounds(port).unwrap().size, SIZE);
}

#[test]
fn vetoing_one_sequence_does_not_veto_a_later_ballistic_sequence() {
    use std::cell::Cell;
    let controller = ScrollController::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let disallow = Rc::new(Cell::new(true));
    let stretch =
        StretchingOverscrollIndicator::new(AxisDirection::Down, scroll(controller.clone(), 750.));
    let listen = NotificationListener::new(stretch).on::<OverscrollIndicatorNotification>({
        let calls = calls.clone();
        let disallow = disallow.clone();
        move |note| {
            calls.borrow_mut().push(note.leading);
            if disallow.get() {
                note.disallow_indicator();
            }
            false
        }
    });
    let mut scene = Scene::new(habitat(listen, false));
    scene.move_once(Offset::new(400., 300.), Offset::new(0., 200.));
    let port = viewport(&scene.tree, scene.tree.root().unwrap()).unwrap();
    assert_eq!(scene.tree.element_bounds(port).unwrap().size, SIZE);
    assert_eq!(*calls.borrow(), [true]);
    disallow.set(false);
    assert!(controller.jump_to(75.));
    scene.pump(0);
    // Release a real 50 px fling before touching the lower edge. A
    // delegate's request_ballistic deliberately pre-clamps its handoff
    // simulation and is not the gesture path used by this reference.
    scene.send(PointerPhase::Down, Offset::new(400., 300.));
    for i in 1..=5 {
        scene.now += 1;
        scene.send(PointerPhase::Move, Offset::new(400., 300. - 10. * i as f32));
    }
    scene.now += 1;
    scene.send(PointerPhase::Up, Offset::new(400., 250.));
    assert!(controller.offset() < controller.max_offset());
    assert_eq!(*calls.borrow(), [true]);
    for _ in 0..3 {
        scene.pump_fling(100);
    }
    assert_eq!(controller.offset(), controller.max_offset());
    assert_eq!(*calls.borrow(), [true, false]);
    assert!(scene.tree.element_bounds(port).unwrap().size.height > SIZE.height);
}

#[test]
fn four_held_pointers_share_the_same_stretch_limit() {
    // The reference's 300 px SizedBox is at a tight 600 px root, not
    // a loose child of a Column as in the short-viewport clipping test.
    let fixture = stretch_fixture(false, true, 20, 34.);
    let mut scene = Scene::new(habitat(fixture, false));
    let rest = stretch_row_center(&scene);
    assert_eq!(rest.y, 51.);
    let mut previous = rest.y;
    let mut releases = Vec::new();
    for pointer in 1..=4 {
        let start = stretch_row_center(&scene);
        let end = start + Offset::new(0., 210.);
        scene.send(PointerPhase::Down, start);
        assert_eq!(scene.pointer, pointer);
        scene.send(PointerPhase::Move, end);
        scene.pump(16);
        let current = stretch_row_center(&scene).y;
        if pointer <= 3 {
            assert!(
                current > previous,
                "pointer {pointer}: {current} <= {previous}"
            );
        } else {
            assert_eq!(
                current, previous,
                "a fourth pointer cannot increase maximum stretch"
            );
        }
        previous = current;
        releases.push((pointer, end));
    }
    assert!(stretch_filter(&mut scene));
    for (pointer, position) in releases {
        scene.tree.dispatch_gesture(PointerEvent {
            pointer,
            position,
            phase: PointerPhase::Up,
            time: scene.base + Duration::from_millis(scene.now),
        });
    }
    scene.pump(16);
    scene.pump(1000);
    assert_eq!(stretch_row_center(&scene), rest);
    assert!(!stretch_filter(&mut scene));
}

const SWITCH_KEYS: [&str; 3] = ["stretch switch 0", "stretch switch 1", "stretch switch 2"];

fn directional_stretch_scene(horizontal: bool, extent: f32, controller: ScrollController) -> Scene {
    use incular_config::Axis;
    let children = SWITCH_KEYS.map(|key| {
        let side = if horizontal {
            SizedBox::new().width(extent)
        } else {
            SizedBox::new().height(extent)
        };
        Box::new(SliverToBoxAdapter::new(Widget::from(side).with_key(key))) as Box<dyn Sliver>
    });
    let axis = if horizontal {
        Axis::Horizontal
    } else {
        Axis::Vertical
    };
    let direction = if horizontal {
        AxisDirection::Right
    } else {
        AxisDirection::Down
    };
    let widget = CustomScrollView::new(children)
        .scroll_direction(axis)
        .physics(ScrollPhysics::ALWAYS_SCROLLABLE)
        .controller(controller);
    Scene::new(habitat(
        StretchingOverscrollIndicator::new(direction, widget),
        false,
    ))
}

fn directional_origins(scene: &Scene, horizontal: bool) -> [f32; 3] {
    SWITCH_KEYS.map(|key| {
        let id = scene.tree.element_with_key(&key.into()).unwrap();
        let bounds = scene.tree.element_bounds(id).unwrap();
        if horizontal {
            assert_eq!(bounds.origin.y, 0.);
            bounds.origin.x
        } else {
            assert_eq!(bounds.origin.x, 0.);
            bounds.origin.y
        }
    })
}

#[test]
fn held_drag_crosses_to_the_opposite_physical_stretch_edge() {
    for horizontal in [false, true] {
        let controller = ScrollController::new();
        let mut scene = directional_stretch_scene(horizontal, 100., controller.clone());
        let rest = [0., 100., 200.];
        assert_eq!(directional_origins(&scene, horizontal), rest);
        assert_eq!(controller.offset(), 0.);
        let middle = Offset::new(400., 300.);
        let primary = |distance| {
            if horizontal {
                Offset::new(distance, 0.)
            } else {
                Offset::new(0., distance)
            }
        };
        scene.send(PointerPhase::Down, middle);
        let positive = if horizontal {
            [102., 205.]
        } else {
            [103., 206.]
        };
        for displacement in [600., 580.] {
            scene.send(PointerPhase::Move, middle + primary(displacement));
            scene.pump(16);
            let [a, b, c] = directional_origins(&scene, horizontal);
            assert_eq!(a, 0.);
            assert!(
                b > positive[0] && c > positive[1],
                "axis {horizontal}: {b}, {c} after {displacement}"
            );
        }
        let opposite = middle + primary(-620.);
        scene.send(PointerPhase::Move, opposite);
        scene.pump(16);
        let [a, b, c] = directional_origins(&scene, horizontal);
        assert!(
            a < -19. && b < 85. && c < 188.,
            "axis {horizontal}: {a}, {b}, {c}"
        );
        scene.send(PointerPhase::Up, opposite);
        scene.pump_fling(16);
        scene.pump_fling(1000);
        assert_eq!(directional_origins(&scene, horizontal), rest);
        assert_eq!(controller.offset(), 0.);
    }
}

fn fling_50_pixels(scene: &mut Scene, direction: f32, microseconds_per_pixel: u64) {
    let start = Offset::new(400., 300.);
    scene.send(PointerPhase::Down, start);
    let origin = scene.base + Duration::from_millis(scene.now);
    for step in 0..=51u64 {
        let phase = if step == 51 {
            PointerPhase::Up
        } else {
            PointerPhase::Move
        };
        scene.tree.dispatch_gesture(PointerEvent {
            pointer: scene.pointer,
            position: start + Offset::new(0., step.min(50) as f32 * direction),
            phase,
            time: origin + Duration::from_micros(step * microseconds_per_pixel),
        });
        if step > 0 && step < 51 && (step * microseconds_per_pixel).is_multiple_of(16000) {
            scene.pump_fling(16);
        }
    }
    scene.tree.layout(Constraints::tight(SIZE)).unwrap();
}

fn settle_stretch(scene: &mut Scene) {
    for _ in 0..90 {
        scene.pump_fling(16);
    }
    assert!(
        !stretch_filter(scene),
        "a settled stretch must release its filter"
    );
}

#[test]
fn ballistic_impact_stretches_toward_the_opposite_edge_at_both_boundaries() {
    let controller = ScrollController::new();
    let mut scene = directional_stretch_scene(false, 250., controller.clone());
    assert_eq!(directional_origins(&scene, false), [0., 250., 500.]);
    assert_eq!(controller.offset(), 0.);

    fling_50_pixels(&mut scene, -1., 100);
    for _ in 0..3 {
        scene.pump_fling(100);
    }
    assert_eq!(controller.offset(), 150.);
    let [a, b, c] = directional_origins(&scene, false);
    assert!(a < -160. && b < 93. && c < 347., "trailing: {a}, {b}, {c}");
    settle_stretch(&mut scene);
    assert_eq!(controller.offset(), 150.);
    assert_eq!(directional_origins(&scene, false), [-150., 100., 350.]);

    fling_50_pixels(&mut scene, 1., 100);
    for _ in 0..4 {
        scene.pump_fling(100);
    }
    assert_eq!(controller.offset(), 0.);
    let [a, b, c] = directional_origins(&scene, false);
    assert_eq!(a, 0.);
    assert!(b > 250.9 && c > 500.9, "leading: {a}, {b}, {c}");
    settle_stretch(&mut scene);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(directional_origins(&scene, false), [0., 250., 500.]);
}

#[test]
fn opposite_scroll_does_not_flip_an_already_receding_stretch() {
    let controller = ScrollController::new();
    let mut scene = directional_stretch_scene(false, 205., controller.clone());
    fling_50_pixels(&mut scene, -1., 100);
    settle_stretch(&mut scene);
    assert_eq!(directional_origins(&scene, false), [-15., 190., 395.]);

    scene.send(PointerPhase::Down, Offset::new(400., 300.));
    scene.send(PointerPhase::Move, Offset::new(400., 100.));
    scene.pump_fling(16);
    let [a, b, c] = directional_origins(&scene, false);
    assert!(a < -25. && b < 185. && c < 392., "held: {a}, {b}, {c}");

    scene.send(PointerPhase::Move, Offset::new(400., 250.));
    scene.pump_fling(100);
    let [receding, _, _] = directional_origins(&scene, false);
    assert!(
        receding < 0.,
        "receding stretch pivot flipped or disappeared"
    );
    assert_eq!(controller.offset(), 0.);

    scene.send(PointerPhase::Up, Offset::new(400., 250.));
    scene.pump_fling(100);
    let [a, _, _] = directional_origins(&scene, false);
    assert!(
        (-6. ..=0.).contains(&a),
        "normalized strength must be <= 0.01: {a}"
    );
    settle_stretch(&mut scene);
    assert_eq!(directional_origins(&scene, false), [0., 205., 410.]);
}

#[test]
fn fast_short_release_increases_the_held_stretch_in_both_axis_directions() {
    for reverse in [false, true] {
        let children = SWITCH_KEYS.map(|key| {
            let child = Widget::from(SizedBox::new().height(250.)).with_key(key);
            Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>
        });
        let controller = ScrollController::new();
        let scroll = CustomScrollView::new(children)
            .reverse(reverse)
            .controller(controller.clone());
        let axis = if reverse {
            AxisDirection::Up
        } else {
            AxisDirection::Down
        };
        let mut scene = Scene::new(habitat(
            StretchingOverscrollIndicator::new(axis, scroll),
            false,
        ));
        let rest = if reverse {
            [350., 100., -150.]
        } else {
            [0., 250., 500.]
        };
        let strength = |scene: &Scene| {
            let [a, b, _] = directional_origins(scene, false);
            if reverse {
                (a - rest[0]) / 250.
            } else {
                (b - rest[1]) / 250.
            }
        };
        assert_eq!(directional_origins(&scene, false), rest);
        assert_eq!(controller.offset(), 0.);
        fling_50_pixels(&mut scene, if reverse { -1. } else { 1. }, 1000);
        let held = strength(&scene);
        for _ in 0..3 {
            scene.pump_fling(17);
        }
        let released = strength(&scene);
        if reverse {
            assert!(
                released < held,
                "reverse release did not increase stretch: {held} -> {released}"
            );
        } else {
            assert!(
                released > held,
                "forward release did not increase stretch: {held} -> {released}"
            );
        }
        settle_stretch(&mut scene);
        assert_eq!(directional_origins(&scene, false), rest);
        assert_eq!(strength(&scene), 0.);
        assert_eq!(controller.offset(), 0.);
    }
}

#[test]
fn near_zero_velocity_at_the_edge_under_high_friction_leaves_no_stretch() {
    use incular_scroll::{
        ClampingScrollSimulation, FlingSimulation, ScrollNotification, ScrollNotificationType,
    };

    let children = SWITCH_KEYS.map(|key| {
        let widget = Widget::from(SizedBox::new().height(250.)).with_key(key);
        Box::new(SliverToBoxAdapter::new(widget)) as Box<dyn Sliver>
    });
    let controller = ScrollController::new();
    let physics = ScrollPhysics::CLAMPING.with_ballistic_factory(|metrics, velocity| {
        let simulation =
            ClampingScrollSimulation::new(f64::from(metrics.pixels), f64::from(velocity))
                .with_friction(0.94);
        Some(FlingSimulation::from(simulation))
    });
    let scroll = CustomScrollView::new(children)
        .physics(physics)
        .controller(controller.clone());
    let velocities = Rc::new(RefCell::new(Vec::new()));
    let scene = NotificationListener::new(StretchingOverscrollIndicator::new(
        AxisDirection::Down,
        scroll,
    ))
    .on::<ScrollNotification>({
        let velocities = velocities.clone();
        move |note| {
            if note.kind == ScrollNotificationType::Overscroll {
                velocities.borrow_mut().push(note.velocity);
            }
            false
        }
    });
    let mut scene = Scene::new(habitat(scene, false));
    assert_eq!(directional_origins(&scene, false), [0., 250., 500.]);
    assert_eq!(controller.offset(), 0.);
    fling_50_pixels(&mut scene, -1., 100);
    for _ in 0..8 {
        scene.pump_fling(300);
    }
    assert_eq!(controller.offset(), 150.);
    assert_eq!(directional_origins(&scene, false), [-150., 100., 350.]);
    assert!(!stretch_filter(&mut scene));
    let velocities = velocities.borrow();
    let terminal = velocities.last().expect("the ballistic crossed the edge");
    assert!(
        (0. ..25.).contains(terminal),
        "unexpected edge velocity: {terminal}"
    );
}

#[test]
fn two_axis_grid_paints_the_requested_edge_only() {
    use incular_config::Axis;
    use incular_widgets::{Center, TwoDimensionalChildDelegate, TwoDimensionalScrollView};

    let mut observed = Vec::new();
    for (axis, delta) in [
        (Axis::Horizontal, Offset::new(40., 0.)),
        (Axis::Vertical, Offset::new(0., 40.)),
    ] {
        for enabled in [false, true] {
            let horizontal = ScrollController::new();
            let vertical = ScrollController::new();
            let grid = TwoDimensionalScrollView::with_controllers(
                TwoDimensionalChildDelegate::new(8, 8, |_| {
                    Some(Widget::box_(Size::new(100., 100.), Color::TRANSPARENT))
                }),
                horizontal.clone(),
                vertical.clone(),
                100.,
                100.,
            );
            let pulls = Rc::new(RefCell::new(Vec::new()));
            let confirmations = Rc::new(RefCell::new(Vec::new()));
            let root = NotificationListener::new(Center::new(
                SizedBox::new().width(320.).height(260.).child(grid),
            ))
            .on_notification({
                let pulls = pulls.clone();
                move |event| {
                    if event.kind == incular_scroll::ScrollNotificationType::Overscroll
                        && event.drag_position.is_some()
                    {
                        pulls.borrow_mut().push(event.metrics.axis);
                    }
                    false
                }
            })
            .on::<OverscrollIndicatorNotification>({
                let confirmations = confirmations.clone();
                move |event| {
                    confirmations.borrow_mut().push(event.leading);
                    false
                }
            });
            let mut scene = Scene::new(habitat(root, enabled));
            assert!(scene.glows().is_empty());
            let start = Offset::new(400., 300.);
            scene.send(PointerPhase::Down, start);
            scene.send(PointerPhase::Move, start + delta);
            scene.pump(20);
            scene.send(PointerPhase::Move, start + delta + delta);
            scene.pump(20);
            scene.pump(50);
            let glows = scene.glows();
            if let Some((_, transform, color)) = glows.first() {
                let tangent = transform.transform_point(Offset::new(10., 0.))
                    - transform.transform_point(Offset::ZERO);
                let edge = transform.transform_point(Offset::ZERO);
                assert_eq!((color.red, color.green, color.blue), (255, 255, 255));
                assert!(color.alpha > 0);
                assert!((edge.x - 240.).abs() < 0.01 && (edge.y - 170.).abs() < 0.01);
                match axis {
                    Axis::Horizontal => assert!(tangent.x.abs() < 0.01 && tangent.y > 0.),
                    Axis::Vertical => assert!(tangent.x > 0. && tangent.y.abs() < 0.01),
                }
            }
            scene.send(PointerPhase::Up, start + delta + delta);
            assert_eq!((horizontal.offset(), vertical.offset()), (0., 0.));
            assert!(
                !pulls.borrow().is_empty(),
                "no contact overscroll on {axis:?}"
            );
            assert!(pulls.borrow().iter().all(|actual| *actual == axis));
            observed.push((axis, enabled, confirmations.borrow().clone(), glows.len()));
        }
    }
    assert_eq!(
        observed,
        [
            (Axis::Horizontal, false, vec![], 0),
            (Axis::Horizontal, true, vec![true], 1),
            (Axis::Vertical, false, vec![], 0),
            (Axis::Vertical, true, vec![true], 1),
        ]
    );
}

#[test]
fn inherited_grid_glow_switches_live_without_replacing_positions_or_viewport_clip() {
    use incular_config::Clip;
    use incular_widgets::{Center, TwoDimensionalChildDelegate, TwoDimensionalScrollView};

    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut grid = TwoDimensionalScrollView::with_controllers(
        TwoDimensionalChildDelegate::new(8, 8, |_| {
            Some(Widget::box_(Size::new(100., 100.), Color::TRANSPARENT))
        }),
        h.clone(),
        v.clone(),
        100.,
        100.,
    );
    grid.viewport_mut().set_clip_behavior(Clip::None);
    let centered: Widget = Center::new(SizedBox::new().width(320.).height(260.).child(grid)).into();
    let view = |enabled| habitat(centered.clone(), enabled);
    let mut scene = Scene::new(view(false));
    let root = scene.tree.root().unwrap();
    let positions = (h.attachment_id().unwrap(), v.attachment_id().unwrap());

    for enabled in [false, true, false, true] {
        scene.tree.update(root, view(enabled)).unwrap();
        scene.pump(0);
        assert!(
            scene.glows().is_empty(),
            "a policy change must not inherit glow ink"
        );
        scene.slow_drag(Offset::new(400., 300.), Offset::new(5., 0.));
        assert_eq!(scene.glows().len(), usize::from(enabled));
        assert_eq!(
            (h.attachment_id().unwrap(), v.attachment_id().unwrap()),
            positions
        );
        assert_eq!((h.offset(), v.offset()), (0., 0.));
        scene.tree.verify_invariants().unwrap();
    }

    for _ in 0..8 {
        scene.pump(125);
    }
    assert!(
        scene.glows().is_empty(),
        "the released edge must finish receding"
    );
    scene.tree.verify_invariants().unwrap();
}

#[test]
fn explicit_grid_stretches_clip_only_the_pulled_axis() {
    use incular_config::{Axis, Clip, RuntimeEnvironment};
    use incular_rendering::ClipCoverage;
    use incular_widgets::{
        Center, MediaQuery, TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    };

    let viewport = Size::new(320., 260.);
    for media in [SIZE, viewport] {
        let h = ScrollController::new();
        let v = ScrollController::new();
        let mut grid = TwoDimensionalScrollView::with_controllers(
            TwoDimensionalChildDelegate::new(8, 8, |_| {
                Some(Widget::box_(
                    Size::new(100., 100.),
                    Color::rgba(18, 40, 80, 255),
                ))
            }),
            h.clone(),
            v.clone(),
            100.,
            100.,
        );
        grid.viewport_mut().set_clip_behavior(Clip::None);
        let horizontal = StretchingOverscrollIndicator::new(AxisDirection::Right, grid)
            .shader_filter(true)
            .clip_behavior(Clip::AntiAlias);
        let vertical = StretchingOverscrollIndicator::new(AxisDirection::Down, horizontal)
            .shader_filter(true)
            .clip_behavior(Clip::AntiAliasWithSaveLayer);
        let body = Center::new(SizedBox::new().width(320.).height(260.).child(vertical));
        let media_query = MediaQuery::new(
            RuntimeEnvironment {
                viewport: media,
                ..Default::default()
            },
            body,
        );
        let mut scene = Scene::new(habitat(media_query, false));
        let effects = |scene: &mut Scene| {
            let mut stretches = Vec::new();
            let mut clips = Vec::new();
            for command in scene.tree.paint().expanded().commands() {
                match command {
                    PaintCommand::PushViewportStretch { axis, strength, .. } => {
                        assert_ne!(*strength, 0.0);
                        stretches.push(*axis);
                    }
                    PaintCommand::PushClipRRect { coverage, .. } => clips.push(*coverage),
                    PaintCommand::PushClip { .. } => clips.push(ClipCoverage::HardEdge),
                    _ => {}
                }
            }
            (stretches, clips)
        };
        assert_eq!(effects(&mut scene), (vec![], vec![]));
        for (axis, delta, clip) in [
            (
                Axis::Horizontal,
                Offset::new(40., 0.),
                ClipCoverage::AntiAlias,
            ),
            (
                Axis::Vertical,
                Offset::new(0., 40.),
                ClipCoverage::AntiAliasWithSaveLayer,
            ),
        ] {
            let origin = Offset::new(400., 300.);
            scene.send(PointerPhase::Down, origin);
            scene.send(PointerPhase::Move, origin + delta);
            scene.pump(20);
            scene.send(PointerPhase::Move, origin + delta + delta);
            scene.pump(20);
            let visible = effects(&mut scene);
            assert_eq!(
                visible,
                (vec![axis], if media == SIZE { vec![clip] } else { vec![] })
            );
            assert_eq!((h.offset(), v.offset()), (0., 0.));
            scene.send(PointerPhase::Up, origin + delta + delta);
            scene.pump(1000);
            scene.pump(1000);
            assert_eq!(effects(&mut scene), (vec![], vec![]));
        }
        scene.tree.verify_invariants().unwrap();
    }
}

#[test]
fn automatic_grid_stretch_uses_only_its_pulled_axis() {
    use incular_config::{Axis, Clip, RuntimeEnvironment};
    use incular_rendering::ClipCoverage;
    use incular_widgets::{
        AndroidOverscrollIndicator, Center, MediaQuery, TwoDimensionalChildDelegate,
        TwoDimensionalScrollView,
    };

    let viewport = Size::new(320., 260.);
    for (media, viewport_clip, decorator_clips) in [
        (SIZE, Clip::None, [Clip::HardEdge; 2]),
        (viewport, Clip::None, [Clip::HardEdge; 2]),
        (
            SIZE,
            Clip::HardEdge,
            [Clip::AntiAlias, Clip::AntiAliasWithSaveLayer],
        ),
        (
            Size::new(viewport.width, SIZE.height),
            Clip::None,
            [Clip::AntiAlias, Clip::AntiAliasWithSaveLayer],
        ),
    ] {
        let h = ScrollController::new();
        let v = ScrollController::new();
        let mut grid = TwoDimensionalScrollView::with_controllers(
            TwoDimensionalChildDelegate::new(8, 8, |_| {
                Some(Widget::box_(
                    Size::new(100., 100.),
                    Color::rgba(18, 40, 80, 255),
                ))
            }),
            h.clone(),
            v.clone(),
            100.,
            100.,
        )
        .decoration_clip_behavior(Axis::Horizontal, decorator_clips[0])
        .decoration_clip_behavior(Axis::Vertical, decorator_clips[1]);
        grid.viewport_mut().set_clip_behavior(viewport_clip);
        let behavior = ScrollBehavior::new()
            .platform(TargetPlatform::Android)
            .overscroll_indicator_style(AndroidOverscrollIndicator::Stretch)
            .stretch_shader_filter(true);
        let mut scene = Scene::new(
            Directionality::new(
                TextDirection::Ltr,
                MediaQuery::new(
                    RuntimeEnvironment {
                        viewport: media,
                        ..Default::default()
                    },
                    ScrollConfiguration::new(Center::new(
                        SizedBox::new().width(320.).height(260.).child(grid),
                    ))
                    .behavior(behavior),
                ),
            )
            .into(),
        );
        let positions = (h.attachment_id(), v.attachment_id());
        assert!(positions.0.is_some() && positions.1.is_some());
        let effects = |scene: &mut Scene| {
            let mut axes = Vec::new();
            let mut clips = Vec::new();
            for command in scene.tree.paint().expanded().commands() {
                match command {
                    PaintCommand::PushViewportStretch { axis, strength, .. } => {
                        assert!(*strength > 0.0);
                        axes.push(*axis);
                    }
                    PaintCommand::PushClip { .. } => clips.push(ClipCoverage::HardEdge),
                    PaintCommand::PushClipRRect { coverage, .. } => clips.push(*coverage),
                    _ => {}
                }
            }
            (axes, clips)
        };
        let baseline = if viewport_clip == Clip::None {
            vec![]
        } else {
            vec![ClipCoverage::HardEdge]
        };
        assert_eq!(effects(&mut scene), (vec![], baseline.clone()));
        for (axis, delta) in [
            (Axis::Horizontal, Offset::new(40., 0.)),
            (Axis::Vertical, Offset::new(0., 40.)),
        ] {
            let origin = Offset::new(400., 300.);
            scene.send(PointerPhase::Down, origin);
            scene.send(PointerPhase::Move, origin + delta);
            scene.pump(20);
            scene.send(PointerPhase::Move, origin + delta + delta);
            scene.pump(20);
            let index = usize::from(axis == Axis::Vertical);
            let mut expected_clips = baseline.clone();
            let bounded = match axis {
                Axis::Horizontal => media.width != viewport.width,
                Axis::Vertical => media.height != viewport.height,
            };
            if bounded {
                let cover = match decorator_clips[index] {
                    Clip::HardEdge => ClipCoverage::HardEdge,
                    Clip::AntiAlias => ClipCoverage::AntiAlias,
                    Clip::AntiAliasWithSaveLayer => ClipCoverage::AntiAliasWithSaveLayer,
                    Clip::None => unreachable!(),
                };
                expected_clips.insert(0, cover);
            }
            assert_eq!(effects(&mut scene), (vec![axis], expected_clips));
            assert_eq!((h.offset(), v.offset()), (0., 0.));
            scene.send(PointerPhase::Up, origin + delta + delta);
            scene.pump(1000);
            scene.pump(1000);
            assert_eq!(effects(&mut scene), (vec![], baseline.clone()));
            assert_eq!((h.attachment_id(), v.attachment_id()), positions);
        }
        scene.tree.verify_invariants().unwrap();
    }
}

#[test]
fn diagonal_grid_pull_nests_both_stretches_and_disabling_retires_them_live() {
    use incular_config::{Axis, Clip, RuntimeEnvironment};
    use incular_rendering::ClipCoverage;
    use incular_widgets::{
        AndroidOverscrollIndicator, Center, DiagonalDragBehavior, MediaQuery,
        TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    };

    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut grid = TwoDimensionalScrollView::with_controllers(
        TwoDimensionalChildDelegate::new(8, 8, |_| {
            Some(Widget::box_(Size::new(100., 100.), Color::WHITE))
        }),
        h.clone(),
        v.clone(),
        100.,
        100.,
    )
    .decoration_clip_behavior(Axis::Horizontal, Clip::AntiAlias)
    .decoration_clip_behavior(Axis::Vertical, Clip::AntiAliasWithSaveLayer);
    grid.scrollable_mut()
        .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
    grid.viewport_mut().set_clip_behavior(Clip::None);
    let body: Widget = Center::new(
        SizedBox::new()
            .width(320.)
            .height(260.)
            .child(Widget::from(grid).with_key("stretched grid")),
    )
    .into();
    let root = |enable| {
        Directionality::new(
            TextDirection::Ltr,
            MediaQuery::new(
                RuntimeEnvironment {
                    viewport: SIZE,
                    ..Default::default()
                },
                ScrollConfiguration::new(body.clone()).behavior(
                    ScrollBehavior::new()
                        .platform(TargetPlatform::Android)
                        .overscroll_indicator_style(AndroidOverscrollIndicator::Stretch)
                        .stretch_shader_filter(true)
                        .overscroll(enable),
                ),
            ),
        )
        .into()
    };
    let mut scene = Scene::new(root(true));
    let root_id = scene.tree.root().unwrap();
    let grid_id = scene
        .tree
        .element_with_key(&"stretched grid".into())
        .unwrap();
    let positions = (h.attachment_id(), v.attachment_id());
    let sample = |scene: &mut Scene| {
        let mut axes = Vec::new();
        let mut clips = Vec::new();
        for command in scene.tree.paint().expanded().commands() {
            match command {
                PaintCommand::PushViewportStretch { axis, strength, .. } => {
                    assert!(*strength > 0.);
                    axes.push(*axis);
                }
                PaintCommand::PushClipRRect { coverage, .. } => clips.push(*coverage),
                _ => {}
            }
        }
        (axes, clips)
    };
    let start = Offset::new(400., 300.);
    let move_by = Offset::new(40., 40.);
    scene.send(PointerPhase::Down, start);
    scene.send(PointerPhase::Move, start + move_by);
    scene.pump(20);
    scene.send(PointerPhase::Move, start + move_by + move_by);
    scene.pump(20);
    assert_eq!(
        sample(&mut scene),
        (
            vec![Axis::Vertical, Axis::Horizontal],
            vec![
                ClipCoverage::AntiAliasWithSaveLayer,
                ClipCoverage::AntiAlias
            ],
        ),
    );
    scene.tree.update(root_id, root(false)).unwrap();
    scene.pump(20);
    assert_eq!(sample(&mut scene), (vec![], vec![]));
    scene.send(PointerPhase::Up, start + move_by + move_by);
    scene.pump(1000);
    scene.tree.update(root_id, root(true)).unwrap();
    scene.pump(20);
    assert_eq!(sample(&mut scene), (vec![], vec![]));
    assert_eq!(
        scene.tree.element_with_key(&"stretched grid".into()),
        Some(grid_id)
    );
    assert_eq!((h.attachment_id(), v.attachment_id()), positions);
    assert_eq!((h.offset(), v.offset()), (0., 0.));
    scene.tree.verify_invariants().unwrap();
}

#[test]
fn grid_release_motion_matches_flutter_for_a_fast_or_held_outward_pull() {
    use incular_config::{Axis, Clip};
    use incular_widgets::{Center, TwoDimensionalChildDelegate, TwoDimensionalScrollView};

    for (axis, delta) in [
        (Axis::Horizontal, Offset::new(40., 0.)),
        (Axis::Vertical, Offset::new(0., 40.)),
    ] {
        for held in [false, true] {
            let h = ScrollController::new();
            let v = ScrollController::new();
            let mut grid = TwoDimensionalScrollView::with_controllers(
                TwoDimensionalChildDelegate::new(8, 8, |_| {
                    Some(Widget::box_(Size::new(102.5, 95.), Color::WHITE))
                }),
                h.clone(),
                v.clone(),
                95.,
                102.5,
            );
            for axis in [Axis::Horizontal, Axis::Vertical] {
                grid.scrollable_mut()
                    .set_axis_physics(axis, Some(ScrollPhysics::clamping()));
            }
            grid.viewport_mut().set_clip_behavior(Clip::None);
            let mut scene = Scene::new(habitat(
                Center::new(SizedBox::new().width(320.).height(260.).child(grid)),
                false,
            ));
            assert_eq!((h.max_offset(), v.max_offset()), (500., 500.));
            let start = Offset::new(400., 300.);
            let send = |scene: &mut Scene, phase, position, millis| {
                scene.tree.dispatch_gesture(PointerEvent {
                    pointer: 1,
                    position,
                    phase,
                    time: scene.base + Duration::from_millis(millis),
                });
            };
            send(&mut scene, PointerPhase::Down, start, 1);
            send(&mut scene, PointerPhase::Move, start + delta, 2);
            scene.pump(20);
            send(&mut scene, PointerPhase::Move, start + delta + delta, 21);
            scene.pump(20);
            assert_eq!((h.offset(), v.offset()), (0., 0.));
            if held {
                scene.pump_fling(300);
                send(&mut scene, PointerPhase::Move, start + delta + delta, 341);
                scene.pump_fling(60);
            }
            send(
                &mut scene,
                PointerPhase::Up,
                start + delta + delta,
                if held { 401 } else { 41 },
            );
            let flutter_trace = [
                0.,
                158.975_307_462_219_52,
                315.905_876_757_196_3,
                470.798_710_376_996_44,
            ];
            for frame in 0..25 {
                scene.pump_fling(20);
                let (moving, stationary) = match axis {
                    Axis::Horizontal => (h.offset(), v.offset()),
                    Axis::Vertical => (v.offset(), h.offset()),
                };
                let expected = if held {
                    0.
                } else {
                    flutter_trace.get(frame).copied().unwrap_or(500.)
                };
                assert!(
                    (f64::from(moving) - expected).abs() < 0.001,
                    "{axis:?}, held={held}, frame {frame}: expected {expected}, got {moving}"
                );
                assert_eq!(stationary, 0.);
            }
            assert!(!h.is_scrolling() && !v.is_scrolling());
            scene.tree.verify_invariants().unwrap();
        }
    }
}

#[test]
fn mixed_grid_edge_effects_preserve_inner_horizontal_outer_vertical_paint_order() {
    use incular_config::{Axis, Clip};
    use incular_widgets::{
        AndroidOverscrollIndicator::{Glow, Stretch},
        Center, DiagonalDragBehavior, Scrollable, TwoDimensionalChildDelegate,
        TwoDimensionalScrollView,
    };

    for horizontal_glows in [true, false] {
        let horizontal = ScrollController::new();
        let vertical = ScrollController::new();
        let inner = Scrollable::new({
            let vertical = vertical.clone();
            move |horizontal| {
                let mut grid = TwoDimensionalScrollView::with_controllers(
                    TwoDimensionalChildDelegate::new(8, 8, |_| {
                        Some(Widget::box_(Size::new(100., 100.), Color::BLACK))
                    }),
                    horizontal.clone(),
                    vertical.clone(),
                    100.,
                    100.,
                )
                .decoration_clip_behavior(Axis::Horizontal, Clip::None)
                .decoration_clip_behavior(Axis::Vertical, Clip::None);
                grid.scrollable_mut()
                    .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
                grid.viewport_mut().set_clip_behavior(Clip::None);
                grid
            }
        })
        .controller(horizontal)
        .scroll_behavior(
            ScrollBehavior::new()
                .platform(TargetPlatform::Android)
                .overscroll_indicator_style(if horizontal_glows { Glow } else { Stretch })
                .stretch_shader_filter(true),
        );
        let root = Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(Center::new(
                SizedBox::new().width(320.).height(260.).child(inner),
            ))
            .behavior(
                ScrollBehavior::new()
                    .platform(TargetPlatform::Android)
                    .overscroll_indicator_style(if horizontal_glows { Stretch } else { Glow })
                    .stretch_shader_filter(true),
            ),
        );
        let mut scene = Scene::new(root.into());
        let origin = Offset::new(400., 300.);
        let delta = Offset::new(40., 40.);
        scene.send(PointerPhase::Down, origin);
        scene.send(PointerPhase::Move, origin + delta);
        scene.pump(20);
        scene.send(PointerPhase::Move, origin + delta + delta);
        scene.pump(20);
        scene.pump(50);
        let mut stretch_axis = None;
        let mut inside = false;
        let mut glow_order = Vec::new();
        for command in scene.tree.paint().expanded().commands() {
            match command {
                PaintCommand::PushViewportStretch { axis, .. } => {
                    stretch_axis = Some(*axis);
                    inside = true;
                }
                PaintCommand::PopEffect => inside = false,
                PaintCommand::FillPath {
                    brush: Brush::Solid(color),
                    ..
                } if color.red == 255 => {
                    assert!(color.alpha > 0);
                    glow_order.push(inside);
                }
                _ => {}
            }
        }
        let expected_stretch = if horizontal_glows {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        assert_eq!(stretch_axis, Some(expected_stretch));
        assert_eq!(
            glow_order,
            [horizontal_glows],
            "stretch axis {expected_stretch:?}"
        );
        scene.tree.verify_invariants().unwrap();
    }
}

#[test]
fn automatic_matrix_stretch_routes_tap_at_the_painted_target_not_its_resting_point() {
    use incular_config::{Axis, Clip};
    use incular_core::Rect;
    use incular_widgets::{
        AndroidOverscrollIndicator, Center, GestureDetector, HitTestBehavior, Positioned,
        SingleChildScrollView, Stack,
    };
    use incular_widgets::{TwoDimensionalChildDelegate, TwoDimensionalScrollView};
    use std::cell::Cell;

    const TARGET: Color = Color::rgba(240, 12, 24, 255);
    let painted_target = |scene: &mut Scene| {
        let mut transform = vec![Transform::IDENTITY];
        for command in scene.tree.paint().expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform: child } => {
                    transform.push(transform.last().unwrap().then(*child));
                }
                PaintCommand::PushMatrixFilter { matrix, stage, .. } => {
                    // Matrix filters resample in viewport coordinates;
                    // their source picture commands still paint in world space.
                    let world_matrix = stage.then(**matrix).then(stage.inverse().unwrap());
                    transform.push(transform.last().unwrap().then(world_matrix));
                }
                PaintCommand::PopTransform | PaintCommand::PopEffect => {
                    transform.pop();
                }
                PaintCommand::Rect { rect, color } if *color == TARGET => {
                    return transform.last().unwrap().transform_rect_bbox(*rect);
                }
                _ => {}
            }
        }
        panic!("the mounted target must paint");
    };
    let center =
        |rect: Rect| rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for view in ["single child", "sliver", "grid"] {
        for use_painted_point in [true, false] {
            let taps = Rc::new(Cell::new(0));
            let local_up = Rc::new(Cell::new(None));
            let target = GestureDetector::new(Widget::box_(Size::new(2., 25.), TARGET))
                .behavior(HitTestBehavior::Opaque)
                .on_tap_up({
                    let local_up = local_up.clone();
                    move |event| local_up.set(Some(event.local_position))
                })
                .on_tap({
                    let taps = taps.clone();
                    move || taps.set(taps.get() + 1)
                });
            let target = Widget::from(
                incular_widgets::Semantics::new(target)
                    .container(true)
                    .label("stretched target"),
            )
            .with_key("matrix hit target");
            let horizontal = ScrollController::new();
            let vertical = ScrollController::new();
            let child = || {
                SizedBox::new()
                    .width(800.)
                    .height(200.)
                    .child(Stack::new([Positioned::new(target.clone())
                        .left(260.)
                        .top(50.)]))
            };
            let scroll: Widget = match view {
                "single child" => SingleChildScrollView::new(child())
                    .scroll_direction(Axis::Horizontal)
                    .physics(ScrollPhysics::clamping())
                    .clip_behavior(Clip::None)
                    .into(),
                "sliver" => CustomScrollView::new([
                    Box::new(SliverToBoxAdapter::new(child())) as Box<dyn Sliver>
                ])
                .scroll_direction(Axis::Horizontal)
                .physics(ScrollPhysics::clamping())
                .clip_behavior(Clip::None)
                .into(),
                _ => {
                    let cells = TwoDimensionalChildDelegate::new(8, 8, move |cell| {
                        let mut box_ = SizedBox::new().width(100.).height(200.);
                        if cell.x_index == 2 && cell.y_index == 0 {
                            box_ = box_.child(Stack::new([Positioned::new(target.clone())
                                .left(60.)
                                .top(50.)]));
                        }
                        Some(Widget::from(box_))
                    });
                    let mut grid = TwoDimensionalScrollView::with_controllers(
                        cells,
                        horizontal.clone(),
                        vertical.clone(),
                        200.,
                        100.,
                    )
                    .decoration_clip_behavior(Axis::Horizontal, Clip::None);
                    for axis in [Axis::Horizontal, Axis::Vertical] {
                        grid.scrollable_mut()
                            .set_axis_physics(axis, Some(ScrollPhysics::clamping()));
                    }
                    grid.viewport_mut().set_clip_behavior(Clip::None);
                    grid.into()
                }
            };
            let body = Center::new(SizedBox::new().width(320.).height(200.).child(scroll));
            let mut scene = Scene::new(
                Directionality::new(
                    TextDirection::Ltr,
                    ScrollConfiguration::new(body).behavior(
                        ScrollBehavior::new()
                            .platform(TargetPlatform::Android)
                            .overscroll_indicator_style(AndroidOverscrollIndicator::Stretch)
                            .stretch_shader_filter(false),
                    ),
                )
                .into(),
            );
            let rest = painted_target(&mut scene);
            let origin = Offset::new(400., 300.);
            scene.send(PointerPhase::Down, origin);
            scene.send(PointerPhase::Move, origin + Offset::new(60., 0.));
            scene.pump(20);
            scene.send(PointerPhase::Move, origin + Offset::new(120., 0.));
            scene.pump(20);
            scene.pump(300);
            scene.send(PointerPhase::Up, origin + Offset::new(120., 0.));
            scene.pump(1);
            let displaced = painted_target(&mut scene);
            assert!(
                displaced.origin.x > rest.origin.x + rest.size.width + 1.,
                "{view}: {displaced:?} {rest:?}"
            );
            let point = center(if use_painted_point { displaced } else { rest });
            let target_element = scene
                .tree
                .element_with_key(&"matrix hit target".into())
                .unwrap();
            let (geometry, size) = scene.tree.element_geometry(target_element).unwrap();
            let geometry = geometry.transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size));
            assert!((center(geometry) - center(displaced)).x.abs() < 0.001);
            assert!((center(geometry) - center(displaced)).y.abs() < 0.001);
            scene.tree.try_update_semantics().unwrap();
            let accessible = scene
                .tree
                .semantics()
                .iter()
                .find_map(|(_, node)| {
                    (node.label.as_deref() == Some("stretched target")).then_some(node.bounds)
                })
                .expect("the actual labeled semantics node")
                .to_owned();
            assert!(
                (center(accessible) - center(displaced)).x.abs() < 0.001,
                "{view} semantics {accessible:?} paint {displaced:?}"
            );
            assert!((center(accessible) - center(displaced)).y.abs() < 0.001);
            assert!((accessible.size.width - displaced.size.width).abs() < 0.001);
            assert!((accessible.size.height - displaced.size.height).abs() < 0.001);
            scene.send(PointerPhase::Down, point);
            scene.send(PointerPhase::Up, point);
            assert_eq!(
                taps.get(),
                usize::from(use_painted_point),
                "{view} tap point {point:?}"
            );
            if use_painted_point {
                let local = local_up.get().expect("tap carries a local point");
                assert!(
                    (local.x - 1.).abs() < 0.001 && (local.y - 12.5).abs() < 0.001,
                    "{local:?}"
                );
            } else {
                assert_eq!(local_up.get(), None);
            }
        }
    }
}

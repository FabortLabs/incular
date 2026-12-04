//! At the default zero cache extent, a PageView must evict an ordinary page
//! after it leaves the viewport, even if both pages were mounted mid-scroll.
//! The pinned Flutter test also checks disposal and fresh state on return.

use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{PageController, PageView, Widget, internal::Key};

#[test]
fn flutter_350_page_view_evicts_plain_page_after_partial_scroll_settles() {
    let page0 = Key::from("page0");
    let page1 = Key::from("page1");
    let extent = Size::new(800., 600.);
    let constraints = Constraints::tight(extent);
    for partial in [false, true] {
        let controller = PageController::new();
        let mut runtime = Runtime::new(
            PageView::new([
                Widget::box_(extent, Color::rgba(0x21, 0x96, 0xf3, 0xff)).with_key(page0.clone()),
                Widget::box_(extent, Color::rgba(0xff, 0x57, 0x22, 0xff)).with_key(page1.clone()),
                Widget::box_(extent, Color::rgba(0x4c, 0xaf, 0x50, 0xff)),
            ])
            .controller(controller.clone())
            .into(),
        )
        .unwrap();
        let start = Instant::now();
        let pump = |runtime: &mut Runtime, frame: u64| {
            runtime
                .run_frame_at(constraints, start + Duration::from_millis(frame * 16))
                .unwrap();
        };
        pump(&mut runtime, 0);
        let first = runtime.tree().element_with_key(&page0).unwrap();
        if partial {
            assert!(controller.jump_to(400.));
            pump(&mut runtime, 1);
            assert_eq!(controller.page(), Some(0.5));
            assert!(runtime.tree().element_exists(first));
            assert!(runtime.tree().element_with_key(&page1).is_some());
        }
        assert!(controller.jump_to_page(1));
        pump(&mut runtime, 2);
        assert_eq!(controller.page(), Some(1.0));
        assert!(runtime.tree().element_with_key(&page1).is_some());
        let still_mounted = runtime.tree().element_exists(first);
        assert!(controller.jump_to_page(0));
        pump(&mut runtime, 3);
        let returned = runtime.tree().element_with_key(&page0).unwrap();
        assert!(
            !still_mounted && returned != first,
            "page0 must unmount away and remount on return (partial={partial}, still_mounted={still_mounted}, same_element={})",
            returned == first
        );
    }
}

#[test]
fn page_cache_boundary_evicts_only_after_the_last_cached_pixel() {
    use incular_widgets::ScrollCacheExtent;

    let extent = Size::new(800., 600.);
    let constraints = Constraints::tight(extent);
    let key = Key::from("first");
    for reverse in [false, true] {
        let controller = PageController::new();
        let mut runtime = Runtime::new(
            PageView::new([
                Widget::box_(extent, Color::WHITE).with_key(key.clone()),
                Widget::box_(extent, Color::BLACK),
                Widget::box_(extent, Color::WHITE),
            ])
            .controller(controller.clone())
            .reverse(reverse)
            .page_snapping(false)
            .allow_implicit_scrolling(true)
            .scroll_cache_extent(ScrollCacheExtent::pixels(40.))
            .into(),
        )
        .unwrap();
        let t = Instant::now();
        runtime.run_frame_at(constraints, t).unwrap();
        let first = runtime.tree().element_with_key(&key).unwrap();
        assert!(controller.jump_to(800.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(16))
            .unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(first));
        assert!(controller.jump_to(839.));
        let (_, stats) = runtime
            .run_frame_at(constraints, t + Duration::from_millis(32))
            .unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(first));
        assert_eq!(
            stats.laid_out_render_objects, 0,
            "scroll stays compositor-only before crossing"
        );

        assert!(controller.jump_to(840.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(48))
            .unwrap();
        assert!(!runtime.tree().element_exists(first));
        assert!(runtime.tree().element_with_key(&key).is_none());
        assert!(controller.jump_to(839.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(64))
            .unwrap();
        assert_ne!(runtime.tree().element_with_key(&key).unwrap(), first);
    }
}

#[test]
fn changing_scroll_axis_rebases_the_fractional_page_and_retains_the_child() {
    use incular_config::Axis;
    use incular_core::Offset;
    use std::{cell::RefCell, rc::Rc};

    let bounds = Constraints::tight(Size::new(200., 120.));
    for fraction in [0.75_f32, 1.25_f32] {
        let controller = PageController::new().with_viewport_fraction(fraction);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let key = Key::from("axis-page-2");
        let children: Vec<_> = (0..6)
            .map(|index| {
                let child = Widget::box_(Size::new(1., 1.), Color::WHITE);
                if index == 2 {
                    child.with_key(key.clone())
                } else {
                    child
                }
            })
            .collect();
        let build = |axis| {
            Widget::from(
                PageView::new(children.clone())
                    .controller(controller.clone())
                    .scroll_direction(axis)
                    .page_snapping(false)
                    .on_page_changed({
                        let changes = changes.clone();
                        move |page| changes.borrow_mut().push(page)
                    }),
            )
        };
        let mut runtime = Runtime::new(build(Axis::Horizontal)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let root = runtime.tree().root().unwrap();
        let pixels = |extent| extent * fraction * 1.6 + (fraction - 1.).max(0.) * extent * 0.5;
        assert!(controller.jump_to(pixels(200.)));
        runtime.run_frame(bounds).unwrap();
        assert!((controller.page().unwrap() - 1.6).abs() < 0.0001);
        let mounted = runtime.tree().element_with_key(&key).unwrap();
        let (vertical_page, vertical_pixels, return_page, return_pixels) = if fraction < 1. {
            (1.6, 144., 1.6, 240.)
        } else {
            (1.64, 261., 1.573_333_3, 418.333_34)
        };
        for (axis, extent, expected_page, expected_pixels) in [
            (Axis::Horizontal, 200., 1.6, pixels(200.)),
            (Axis::Vertical, 120., vertical_page, vertical_pixels),
            (Axis::Horizontal, 200., return_page, return_pixels),
        ] {
            runtime.schedule_update(root, build(axis)).unwrap();
            runtime.run_frame(bounds).unwrap();
            let page = controller.page().unwrap();
            let actual = controller.try_page_position().unwrap().offset();
            assert!(
                (page - expected_page).abs() < 0.0001,
                "{fraction} {axis:?}: page {page}, pixels {actual}"
            );
            assert!(
                (actual - expected_pixels).abs() < 0.0001,
                "{fraction} {axis:?}: {actual}"
            );
            assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
            let expected =
                (1. - fraction).max(0.) * extent * 0.5 + 2. * extent * fraction - expected_pixels;
            let origin = runtime.tree().element_bounds(mounted).unwrap().origin;
            let target = if axis == Axis::Horizontal {
                Offset::new(expected, 0.)
            } else {
                Offset::new(0., expected)
            };
            assert!(
                (origin.x - target.x).abs() < 0.0001 && (origin.y - target.y).abs() < 0.0001,
                "{fraction} {axis:?}: {origin:?} vs {target:?}"
            );
        }
        assert_eq!(*changes.borrow(), [2]);
    }
}

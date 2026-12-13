use incular_config::{AxisDirection, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, GlobalKey, ScrollController, Scrollable, ShowOnScreen,
    TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn view_rect(x: f32, y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(200.0, 200.0))
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

struct Scenario {
    directions: (AxisDirection, AxisDirection),
    visible: ChildVicinity,
    visible_at: (f32, f32),
    cached: ChildVicinity,
    cached_at: (f32, f32),
    shown_at: (f32, f32),
    offsets: (f32, f32),
}

fn check(s: Scenario) {
    let h = ScrollController::new();
    let v = ScrollController::new();
    let near = GlobalKey::new();
    let far = GlobalKey::new();
    let delegate = TwoDimensionalChildDelegate::new(6, 6, move |cell| {
        let child = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
        Some(if cell == s.visible {
            child.with_key(near)
        } else if cell == s.cached {
            child.with_key(far)
        } else {
            child
        })
    });
    let mut viewport = TwoDimensionalViewport::new(delegate, h.clone(), v.clone(), 200.0, 200.0);
    viewport.set_cache_extent(500.0, CacheExtentStyle::Pixels);
    viewport.set_axis_directions(s.directions.0, s.directions.1);
    let mut tree = WidgetTree::new();
    tree.mount(viewport.into()).unwrap();
    frame(&mut tree);

    let visible = tree.element_with_key(&near.into()).unwrap();
    assert_eq!(
        tree.element_bounds(visible),
        Some(view_rect(s.visible_at.0, s.visible_at.1))
    );
    assert_eq!(
        Scrollable::show_on_screen(&tree, visible, ShowOnScreen::new()),
        0
    );
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));

    let cached = tree.element_with_key(&far.into()).unwrap();
    assert_eq!(
        tree.element_bounds(cached),
        Some(view_rect(s.cached_at.0, s.cached_at.1))
    );
    assert_eq!(
        Scrollable::show_on_screen(&tree, cached, ShowOnScreen::new()),
        1
    );
    assert_eq!((h.offset(), v.offset()), s.offsets);
    frame(&mut tree);
    assert_eq!(
        tree.element_bounds(cached),
        Some(view_rect(s.shown_at.0, s.shown_at.1))
    );
    assert_eq!(
        Scrollable::show_on_screen(&tree, cached, ShowOnScreen::new()),
        0
    );
    assert_eq!((h.offset(), v.offset()), s.offsets);
}

#[test]
fn reveals_one_axis_independently_in_forward_and_reverse_directions() {
    use AxisDirection::{Down, Left, Right, Up};
    let cell = ChildVicinity::new;
    for s in [
        Scenario {
            directions: (Right, Down),
            visible: cell(0, 0),
            visible_at: (0.0, 0.0),
            cached: cell(0, 3),
            cached_at: (0.0, 600.0),
            shown_at: (0.0, 400.0),
            offsets: (0.0, 200.0),
        },
        Scenario {
            directions: (Right, Down),
            visible: cell(1, 0),
            visible_at: (200.0, 0.0),
            cached: cell(5, 0),
            cached_at: (1000.0, 0.0),
            shown_at: (600.0, 0.0),
            offsets: (400.0, 0.0),
        },
        Scenario {
            directions: (Right, Up),
            visible: cell(0, 0),
            visible_at: (0.0, 400.0),
            cached: cell(0, 3),
            cached_at: (0.0, -200.0),
            shown_at: (0.0, 0.0),
            offsets: (0.0, 200.0),
        },
        Scenario {
            directions: (Left, Down),
            visible: cell(0, 0),
            visible_at: (600.0, 0.0),
            cached: cell(4, 0),
            cached_at: (-200.0, 0.0),
            shown_at: (0.0, 0.0),
            offsets: (200.0, 0.0),
        },
    ] {
        check(s);
    }
}

#[test]
fn both_axes_match_flutters_projected_rectangle_handoff() {
    use AxisDirection::{Down, Left, Right, Up};
    let cell = ChildVicinity::new;
    for s in [
        Scenario {
            directions: (Right, Down),
            visible: cell(1, 1),
            visible_at: (200.0, 200.0),
            cached: cell(5, 4),
            cached_at: (1000.0, 800.0),
            shown_at: (600.0, 200.0),
            offsets: (400.0, 600.0),
        },
        Scenario {
            directions: (Left, Up),
            visible: cell(1, 1),
            visible_at: (400.0, 200.0),
            cached: cell(5, 4),
            cached_at: (-400.0, -400.0),
            shown_at: (0.0, 200.0),
            offsets: (400.0, 600.0),
        },
    ] {
        check(s);
    }
}

#[test]
fn implicit_reveal_only_moves_axes_that_allow_implicit_scrolling() {
    use incular_widgets::ScrollPhysics;
    for (allow_h, allow_v, expected, moved) in [
        (false, false, (0.0, 0.0), 0),
        (true, false, (400.0, 0.0), 1),
        (false, true, (0.0, 400.0), 1),
        (true, true, (400.0, 600.0), 1),
    ] {
        let h = ScrollController::new();
        let v = ScrollController::new();
        let key = GlobalKey::new();
        let delegate = TwoDimensionalChildDelegate::new(6, 6, move |cell| {
            let widget = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
            Some(if cell == ChildVicinity::new(5, 4) {
                widget.with_key(key)
            } else {
                widget
            })
        });
        let mut viewport =
            TwoDimensionalViewport::new(delegate, h.clone(), v.clone(), 200.0, 200.0);
        viewport.set_cache_extent(500.0, CacheExtentStyle::Pixels);
        viewport.set_physics(
            ScrollPhysics::clamping().with_implicit_scrolling(allow_h),
            ScrollPhysics::clamping().with_implicit_scrolling(allow_v),
        );
        let mut tree = WidgetTree::new();
        tree.mount(viewport.into()).unwrap();
        frame(&mut tree);
        let target = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(
            Scrollable::show_on_screen(&tree, target, ShowOnScreen::new()),
            moved
        );
        assert_eq!((h.offset(), v.offset()), expected);
    }
}

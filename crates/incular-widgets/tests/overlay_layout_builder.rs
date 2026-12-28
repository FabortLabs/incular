//! Flutter's `OverlayPortal.overlayChildLayoutBuilder`.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Align, Alignment, HitTestBehavior, MetaData, OverlayChildLayoutInfo, OverlayPortal, Positioned,
    Stack, Widget,
};

fn painted_rects(list: &DisplayList) -> Vec<(Rect, Color)> {
    let mut transforms = vec![Transform::IDENTITY];
    let mut rects = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let current = *transforms.last().unwrap();
                transforms.push(current.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } => {
                rects.push((
                    transforms.last().unwrap().transform_rect_bbox(*rect),
                    *color,
                ));
            }
            _ => {}
        }
    }
    rects
}

const MENU: Color = Color::rgba(0, 0, 255, 255);

#[test]
fn the_overlay_is_built_from_the_anchor_geometry() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let portal = {
        let seen = seen.clone();
        OverlayPortal::new(Widget::box_(Size::new(40., 20.), Color::WHITE))
            .show(true)
            .overlay_child_layout_builder(move |_, info: OverlayChildLayoutInfo| {
                seen.borrow_mut().push(info);
                let anchor = info.anchor_rect;
                Stack::new([Widget::from(
                    Positioned::new(Widget::box_(Size::new(30., 30.), MENU))
                        .left(anchor.origin.x)
                        .top(anchor.origin.y + anchor.size.height),
                )])
                .into()
            })
    };
    let mut tree = WidgetTree::new();
    tree.mount(
        MetaData::new("background")
            .behavior(HitTestBehavior::Opaque)
            .child(Align::new(Alignment::CENTER, portal))
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let info = *seen.borrow().last().expect("built");
    // The anchor is centered: (200 - 40) / 2 and (100 - 20) / 2.
    assert_eq!(
        info,
        OverlayChildLayoutInfo {
            anchor_rect: Rect::from_origin_size(Offset::new(80., 40.), Size::new(40., 20.)),
            child_size: Size::new(40., 20.),
            child_paint_transform: incular_core::Matrix4::translation(80., 40., 0.),
            overlay_size: Size::new(200., 100.),
        }
    );
    let menu: Vec<_> = painted_rects(&tree.paint())
        .into_iter()
        .filter(|(_, color)| *color == MENU)
        .map(|(rect, _)| rect)
        .collect();
    assert_eq!(
        menu,
        [Rect::from_origin_size(
            Offset::new(80., 60.),
            Size::new(30., 30.)
        )]
    );
    // The overlay fills the view but only its content is hit.
    let menu_hit = tree.hit_test(Offset::new(90., 70.)).expect("menu hit");
    let anchor_hit = tree.hit_test(Offset::new(90., 45.)).expect("anchor hit");
    assert_ne!(menu_hit, anchor_hit);
    assert_eq!(
        tree.hit_test(Offset::new(5., 5.)),
        tree.hit_test(Offset::new(6., 6.))
    );
}

#[test]
fn measured_popups_paint_and_hit_directly_above_their_current_entries() {
    use incular_widgets::{OverlayHost, TransientPresentation};
    use std::time::Instant;

    let overlay = |order: [&'static str; 3], show_b| {
        let entries = order.map(|name| {
            let anchor = Widget::box_(Size::new(100., 100.), Color::BLACK).with_key(name);
            let (entry, key, color) = match name {
                "a" => ("entry a", "popup a", MENU),
                "b" => ("entry b", "popup b", Color::WHITE),
                _ => return anchor,
            };
            Widget::from(
                OverlayPortal::new(anchor)
                    .presentation(TransientPresentation::Overlay)
                    .show(name == "a" || show_b)
                    .overlay_child_layout_builder(move |_, _| {
                        Widget::box_(Size::new(100., 100.), color).with_key(key)
                    }),
            )
            .with_key(entry)
        });
        Widget::from(OverlayHost::with_rendered_bounds(Stack::new(entries)))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(overlay(["a", "b", "cover"], true)).unwrap();
    for (order, show_b, winner, color) in [
        (["a", "b", "cover"], true, "cover", Color::BLACK),
        (["cover", "b", "a"], true, "popup a", MENU),
        (["cover", "a", "b"], true, "popup b", Color::WHITE),
        (["cover", "a", "b"], false, "b", Color::BLACK),
    ] {
        tree.update(root, overlay(order, show_b)).unwrap();
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        assert_eq!(painted_rects(&tree.paint()).last().unwrap().1, color);
        let point = Offset::new(30., 30.);
        let expected = tree.render_id(tree.element_with_key(&winner.into()).unwrap());
        assert_eq!(tree.hit_test(point), expected, "{winner}");
        assert_eq!(tree.pointer_hit_test(point).target(), expected, "{winner}");
        let allocated = incular_tests::alloc::allocations_during(|| {
            std::hint::black_box(tree.hit_test(point));
            std::hint::black_box(tree.pointer_hit_test(point));
        });
        assert_eq!(allocated, 0, "hit testing over {winner}");
    }
}

#[test]
fn measured_popups_above_the_same_entry_follow_show_order() {
    use incular_widgets::{OverlayHost, OverlayPortalController, TransientPresentation};
    use std::time::Instant;

    let a = OverlayPortalController::new();
    let b = OverlayPortalController::new();
    // The first child shows last. Its popup must cover the second one.
    b.show();
    a.show();
    let portal = |controller, key: &'static str, color| {
        Widget::from(
            OverlayPortal::new(Widget::box_(Size::new(100., 100.), Color::BLACK))
                .presentation(TransientPresentation::Overlay)
                .controller(controller)
                .overlay_child_layout_builder(move |_, _| {
                    Widget::box_(Size::new(100., 100.), color).with_key(key)
                }),
        )
    };
    let entry = Stack::new([portal(a, "first", MENU), portal(b, "second", Color::WHITE)]);
    let mut tree = WidgetTree::new();
    tree.mount(OverlayHost::with_rendered_bounds(Stack::new([entry])).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(painted_rects(&tree.paint()).last().unwrap().1, MENU);
    let point = Offset::new(30., 30.);
    let expected = tree.render_id(tree.element_with_key(&"first".into()).unwrap());
    assert_eq!(tree.hit_test(point), expected);
    assert_eq!(tree.pointer_hit_test(point).target(), expected);
}

#[test]
fn an_independent_popup_still_gets_first_hit_above_a_measured_host() {
    use incular_widgets::{OverlayHost, TransientPresentation};
    use std::time::Instant;

    let portal = |show, key: &'static str| {
        Widget::from(
            OverlayPortal::new(Widget::box_(Size::new(100., 100.), Color::BLACK))
                .presentation(TransientPresentation::Overlay)
                .show(show)
                .overlay_child_layout_builder(move |_, _| {
                    Widget::box_(Size::new(100., 100.), MENU).with_key(key)
                }),
        )
    };
    let content = |show| {
        let measured = OverlayHost::with_rendered_bounds(Stack::new([portal(true, "measured")]));
        Widget::from(Stack::new([portal(show, "independent"), measured.into()]))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(content(false)).unwrap();
    let point = Offset::new(30., 30.);
    for (show, winner) in [
        (false, "measured"),
        (true, "independent"),
        (false, "measured"),
    ] {
        tree.update(root, content(show)).unwrap();
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let expected = tree.render_id(tree.element_with_key(&winner.into()).unwrap());
        assert_eq!(tree.hit_test(point), expected, "{winner}");
        assert_eq!(tree.pointer_hit_test(point).target(), expected, "{winner}");
    }
}

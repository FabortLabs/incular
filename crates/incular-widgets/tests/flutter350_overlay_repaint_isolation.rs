//! Overlay show/hide propagation from Flutter 3.50.0 overlay_portal_test.dart.

use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::{
    Align, CustomPaint, CustomPainter, OverlayPortal, OverlayPortalController, RepaintBoundary,
    TransientPresentation, Widget, internal::WidgetTree,
};

const PANEL_COLOR: Color = Color::rgba(61, 17, 133, 255);

struct AnchorPainter(Rc<Cell<u8>>);

impl CustomPainter for AnchorPainter {
    fn paint(&self, _: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        DisplayList::default()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn verify_repaint_invalidation(was_open: bool) {
    let controller = OverlayPortalController::new();
    if was_open {
        controller.show();
    }
    let paints = Rc::new(Cell::new(0));
    let anchor = Widget::from(CustomPaint::from_painter(
        Size::new(10., 10.),
        AnchorPainter(paints.clone()),
    ))
    .with_key("recorded anchor");
    let portal = OverlayPortal::new(anchor)
        .controller(controller.clone())
        .presentation(TransientPresentation::Overlay)
        .overlay_child_layout_builder(|_, _| {
            Align::new(
                Alignment::BOTTOM_RIGHT,
                Widget::box_(Size::new(20., 20.), PANEL_COLOR),
            )
            .into()
        });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(RepaintBoundary::new(Align::new(Alignment::TOP_LEFT, portal)).into())
        .unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    tree.layout(viewport).unwrap();
    let assert_panel = |list: DisplayList, shown: bool| {
        let panels = list
            .expanded()
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == PANEL_COLOR))
            .count();
        assert_eq!(panels, usize::from(shown));
    };
    assert_panel(tree.paint(), was_open);
    assert_eq!(paints.get(), 1);
    let anchor = tree.element_with_key(&"recorded anchor".into()).unwrap();
    let anchor_render = tree.render_id(anchor).unwrap();
    let overlay_root = tree.render_id(root).unwrap();
    assert_eq!(tree.render_needs_paint(anchor_render), Some(false));
    assert_eq!(tree.render_needs_paint(overlay_root), Some(false));

    if was_open {
        controller.hide();
    } else {
        controller.show();
    }
    // Compare at the same phase as Flutter: layout is done and no new paint
    // or composition has happened yet.
    tree.layout(viewport).unwrap();
    assert_eq!(tree.render_needs_paint(overlay_root), Some(true));
    assert_eq!(tree.render_needs_paint(anchor_render), Some(false));
    assert_eq!(
        tree.element_with_key(&"recorded anchor".into()),
        Some(anchor)
    );
    assert_panel(tree.paint(), !was_open);
    assert_eq!(paints.get(), 1, "unchanged anchor's painter was reused");
    assert_eq!(tree.render_needs_paint(overlay_root), Some(false));
}

#[test]
fn opening_a_portal_invalidates_overlay_paint_but_not_its_anchor() {
    // overlay_portal_test.dart:1354
    verify_repaint_invalidation(false);
}

#[test]
fn dismissing_a_portal_invalidates_overlay_paint_but_not_its_anchor() {
    // overlay_portal_test.dart:1372
    verify_repaint_invalidation(true);
}

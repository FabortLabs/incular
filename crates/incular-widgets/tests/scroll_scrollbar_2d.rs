//! Scrollbar and two-dimensional scrolling coverage.
//!
//! Fifth scrolling group: the retained overlay scrollbar (`scrollbar_*`
//! geometry shared by paint and input in `incular-scroll`, driven through
//! `WidgetTree::scrollbar_pointer`), the standalone `RawScrollbar` value
//! (single `geometry()` owner for paint and input), and the
//! two-dimensional scroll engine. Wheel, draggable sheets, and physics
//! internals belong to later groups; the existing `advanced_scrolling`
//! suite covers their basics and is referenced, not duplicated.

mod common;

use common::*;
use incular_config::{Axis, AxisDirection, Constraints};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_rendering::PaintCommand;
use incular_scroll::MetricOwner;
use incular_widgets::{
    Column, DiagonalDragBehavior, RawScrollbar, RawScrollbarOrientation, RawScrollbarStyle,
    TwoDimensionalChildDelegate, TwoDimensionalConstraints, TwoDimensionalScrollView,
    TwoDimensionalScrollable, TwoDimensionalViewport, internal::TreeError,
};
use std::time::{Duration, Instant};

/// Plays Flutter's `RawScrollbar` fade-in (`_kScrollbarFadeDuration`, 300 ms,
/// widgets/scrollbar.dart): the thumb is transparent at rest and cannot be
/// painted or pressed until the fade has run.
fn settle_fade(tree: &mut WidgetTree) {
    let start = Instant::now();
    tree.pump_scrollbar_fades(start);
    tree.pump_scrollbar_fades(start + Duration::from_millis(300));
}

/// A standalone scrollbar with `thumbVisibility: true`, fully faded in.
fn shown_bar(controller: ScrollController) -> RawScrollbar {
    let mut bar = RawScrollbar::new(controller);
    bar.set_style(RawScrollbarStyle {
        thumb_visibility: Some(true),
        ..RawScrollbarStyle::default()
    });
    settle_bar(&mut bar);
    bar
}

fn settle_bar(bar: &mut RawScrollbar) {
    let start = Instant::now();
    bar.tick(start);
    bar.tick(start + Duration::from_millis(300));
}

fn rows(count: usize) -> Vec<Widget> {
    (0..count)
        .map(|_| Widget::box_(Size::new(80., 40.), Color::WHITE))
        .collect()
}

fn mount_tight(
    tree: &mut WidgetTree,
    widget: Widget,
    w: f32,
    h: f32,
) -> incular_widgets::internal::ElementId {
    let root = tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(Size::new(w, h)))
        .expect("layout");
    root
}

/// These automatic-scrollbar fixtures paint white list rows. The neutral
/// track and thumb are rectangular, unlike an explicitly rounded overlay.
/// Rects are in the scene's coordinates: the thumb is a picture at the
/// origin of its own translated layer.
fn scrollbar_rect_fills(tree: &mut WidgetTree) -> Vec<(incular_core::Rect, Color)> {
    let mut offsets = vec![Offset::ZERO];
    let mut fills = Vec::new();
    for command in visible(&tree.paint()).commands() {
        let offset = *offsets.last().unwrap();
        match command {
            PaintCommand::PushTransform { transform } => {
                offsets.push(offset + transform.translation_offset());
            }
            PaintCommand::PopTransform => {
                offsets.pop();
            }
            PaintCommand::Rect { rect, color } if *color != Color::WHITE => fills.push((
                incular_core::Rect::from_origin_size(rect.origin + offset, rect.size),
                *color,
            )),
            PaintCommand::RRect {
                brush: incular_rendering::Brush::Solid(color),
                ..
            } if *color != Color::WHITE => panic!("automatic scrollbar rounded a neutral fill"),
            _ => {}
        }
    }
    fills
}

fn thumb_rects(tree: &mut WidgetTree) -> Vec<incular_core::Rect> {
    scrollbar_rect_fills(tree)
        .into_iter()
        .map(|(rect, _)| rect)
        .collect()
}

fn grid_view() -> TwoDimensionalScrollView<incular_widgets::ChildVicinity> {
    TwoDimensionalScrollView::new(TwoDimensionalChildDelegate::new(10, 12, Some), 20., 30.)
}

#[test]
fn overlay_scrollbar_thumb_tracks_extents() {
    // Five 40px rows in a 100px viewport scroll 100px; the painted thumb
    // is viewport/content of the track and sits at the offset fraction.
    // Flutter 3.41.7 widgets/scrollbar.dart: thumbVisibility null keeps the
    // thumb hidden at rest, so this scenario sets thumbVisibility: true.
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    tree.update_compositor(Instant::now()).expect("compositor");
    assert_eq!(controller.max_offset(), 100.);
    let thumbs = thumb_rects(&mut tree);
    assert_eq!(thumbs.len(), 1);
    // Flutter RenderScrollbar thumb length: max(minLength 18.0, 100 * 100 / 200) = 50.
    assert_eq!(thumbs[0].size.height, 50.);
    assert_eq!(thumbs[0].origin.y, 0.);

    assert!(controller.jump_to(50.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_compositor(Instant::now()).expect("compositor");
    let thumbs = thumb_rects(&mut tree);
    assert_eq!(thumbs.len(), 1);
    // Half the 50px travel at half offset.
    assert_eq!(thumbs[0].origin.y, 25.);
    assert_eq!(thumbs[0].size.height, 50.);

    // Zero scrollable range hides the overlay: content fits, so only the
    // (transparent, unpainted) track would remain.
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(2)).into(),
        100.,
        100.,
    );
    tree.update_compositor(Instant::now()).expect("compositor");
    assert!(thumb_rects(&mut tree).is_empty());
}

#[test]
fn overlay_scrollbar_style_toggles_paint() {
    // Flutter 3.41.7 widgets/scrollbar.dart: the default-style thumb is only
    // painted at rest with thumbVisibility: true.
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    tree.update_compositor(Instant::now()).expect("compositor");
    // Default style: transparent track, one thumb rrect.
    assert_eq!(thumb_rects(&mut tree).len(), 1);

    // An opaque track paints both rects through the same geometry.
    // Paint-only controller mutations apply on the next viewport
    // repaint, which a scroll-driven layout provides (the revision bump
    // is for reactive observation, not push invalidation).
    controller.set_scrollbar_style(incular_scroll::ScrollbarStyle {
        track_color: Color::rgba(0, 0, 0, 255),
        ..incular_scroll::ScrollbarStyle::default()
    });
    assert!(controller.jump_to(10.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_compositor(Instant::now()).expect("compositor");
    let rects = thumb_rects(&mut tree);
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].size, Size::new(6., 100.));

    // Without thumbVisibility the overlay fades out (track included), while
    // content keeps its offset.
    controller.set_scrollbar_thumb_visibility(false);
    settle_fade(&mut tree);
    tree.update_compositor(Instant::now()).expect("compositor");
    assert_eq!(thumb_rects(&mut tree).len(), 0);
    assert_eq!(controller.offset(), 10.);
    // Flutter's hitTestInteractive lets a hovering mouse reach a transparent
    // scrollbar (padded around the thumb), which brings it back into view.
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 50.)));
    settle_fade(&mut tree);
    tree.update_compositor(Instant::now()).expect("compositor");
    assert_eq!(thumb_rects(&mut tree).len(), 2);
}

#[test]
fn overlay_scrollbar_drag_and_track_share_geometry() {
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    // The thumb occupies the top 50px of the right-edge track.
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 60.)));
    assert_eq!(controller.offset(), 100.);
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 60.)));

    // A track click below the thumb animates 80% of a viewport; a click
    // above pages back. Both derive from the same painted geometry.
    assert!(controller.jump_to(0.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 90.)));
    let now = Instant::now();
    tree.pump_scroll_flings(now, false);
    tree.pump_scroll_flings(now + std::time::Duration::from_millis(100), false);
    assert_eq!(controller.offset(), 80.);
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    let next = now + std::time::Duration::from_millis(120);
    tree.pump_scroll_flings(next, false);
    tree.pump_scroll_flings(next + std::time::Duration::from_millis(100), false);
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn retained_thumb_drag_brackets_one_activity() {
    // Through production input dispatch: thumb down opens one activity,
    // the move publishes a plain Update, release closes with End — exact
    // order, single bracket.
    use incular_core::PointerPhase;
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 60.)));
    assert_eq!(controller.offset(), 100.);
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 60.)));
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, End],
        "one bracket around a plain move"
    );
}

#[test]
fn retained_press_during_open_activity_takes_over_silently() {
    // Through production input dispatch: an app-opened bracket taken
    // over by a thumb press continues with a single Start and closes
    // once on release.
    use incular_core::PointerPhase;
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    assert!(controller.begin_activity());
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 60.)));
    assert_eq!(controller.offset(), 100.);
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 60.)));
    assert_eq!(events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn retained_reentrant_end_starts_fresh_bracket() {
    // An End listener opening a fresh owned bracket during a retained
    // release observes the freed bracket and keeps the new one: the
    // fresh Start follows the drag's End.
    use incular_core::PointerPhase;
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller_for_listener = controller.clone();
    let taken_handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let taken_for_listener = taken_handle.clone();
    let settled = std::rc::Rc::new(std::cell::Cell::new(false));
    let settled_for_listener = settled.clone();
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == End
                && !settled_for_listener.get()
                && taken_for_listener.borrow().is_none()
            {
                *taken_for_listener.borrow_mut() = Some(
                    controller_for_listener
                        .start_owned_activity(incular_scroll::ActivityOrigin::Scrollbar),
                );
            }
            false
        }
    });
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 60.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 60.)));
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, End, Start],
        "fresh bracket opens inside retained release"
    );
    let taken = taken_handle
        .borrow_mut()
        .take()
        .expect("listener retained its fresh bracket");
    assert!(!controller.begin_activity(), "fresh bracket survives");
    settled.set(true);
    assert!(taken.finish());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, End, Start, End]
    );
}

#[test]
fn retained_replacement_mid_drag_ends_old_bracket() {
    // The press-time bracket survives a viewport controller swap: later
    // moves resolve the replacement for geometry, but release closes
    // only the held controller — never the replacement's activity.
    use incular_core::PointerPhase;
    let controller = ScrollController::new();
    let replacement = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    let old_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let new_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_old = old_ends.clone();
    let counted_new = new_ends.clone();
    let _old_subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_old.set(counted_old.get() + 1);
        }
        false
    });
    let _new_subscription = replacement.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_new.set(counted_new.get() + 1);
        }
        false
    });
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    tree.update(
        root,
        incular_widgets::ListView::new(rows(5))
            .controller(replacement.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 60.)));
    assert_eq!(replacement.offset(), 100.);
    assert_eq!(controller.offset(), 0.);
    // The move lands on the replacement as a changed jump outside any open
    // bracket there, so it brackets itself Start, Update, End, as Flutter's
    // jumpTo does (scroll_position_with_single_context.dart:197-206;
    // scroll-005). That self-contained End is the replacement's only one.
    assert_eq!(new_ends.get(), 1);
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 60.)));
    // Release closes only the held controller's bracket.
    assert_eq!(old_ends.get(), 1);
    assert_eq!(new_ends.get(), 1);
    assert!(replacement.begin_activity());
    assert!(replacement.end_activity());
}

#[test]
fn retained_unmount_and_close_end_drag_bracket() {
    // Unmounting the scrollbar mid-drag closes the bracket with End;
    // dropping the tree with a live drag clears it silently instead —
    // and both controllers drive normally afterward.
    use incular_core::PointerPhase;
    use incular_scroll::ScrollNotificationType::End;
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    tree.update(
        root,
        incular_widgets::ListView::new(Vec::<Widget>::new()).into(),
    )
    .expect("unmount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(ends.get(), 1, "unmount ends the open drag");
    assert_eq!(controller.metric_owner(), None);
    let second = ScrollController::new();
    second.set_scrollbar_thumb_visibility(true);
    let second_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_second = second_ends.clone();
    let _second_subscription = second.add_listener(move |notification| {
        if notification.kind == End {
            counted_second.set(counted_second.get() + 1);
        }
        false
    });
    let mut closed = WidgetTree::new();
    mount_tight(
        &mut closed,
        incular_widgets::ListView::new(rows(5))
            .controller(second.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut closed);
    assert!(closed.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    drop(closed);
    assert_eq!(second.metric_owner(), None);
    assert_eq!(second_ends.get(), 0, "tree close stays silent");
    assert!(second.begin_activity());
    assert!(second.end_activity());
}

#[test]
fn overlay_scrollbar_cached_paint_updates_hit_geometry() {
    // Flutter 3.41.7 widgets/scrollbar.dart: thumbVisibility: true keeps the
    // thumb painted at rest so its cached paint and hit geometry can be read.
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    settle_fade(&mut tree);
    tree.update_compositor(Instant::now()).expect("compositor");
    let _ = tree.paint();
    let before = tree.diagnostics();

    assert!(controller.jump_to(50.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_compositor(Instant::now()).expect("compositor");
    // The thumb repaints at the new offset while retained pictures
    // replay, and the drag path consumes the updated geometry: grabbing
    // the moved thumb and dragging to the track end reaches the max.
    let thumbs = thumb_rects(&mut tree);
    assert_eq!(thumbs.len(), 1);
    assert_eq!(thumbs[0].origin.y, 25.);
    let after = tree.diagnostics();
    assert!(after.display_lists_reused > before.display_lists_reused);
    let grab = Offset::new(96., 30.);
    assert!(tree.scrollbar_pointer(PointerPhase::Down, grab));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 95.)));
    assert_eq!(controller.offset(), 100.);
    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 95.)));
    let _ = root;
}

#[test]
fn raw_scrollbar_geometry_covers_orientations() {
    // Flutter 3.50.0 widgets/scrollbar.dart: `_kScrollbarThickness` is 6.0 and
    // the thumb length is max(minLength 18.0, trackExtent * viewport / content).
    // Each position has content spanning five of its own viewport lengths.
    // The thumb is shown explicitly (thumbVisibility: true) so geometry is visible.
    for (orientation, track_origin, track_size, thumb_size) in [
        (
            RawScrollbarOrientation::Right,
            Offset::new(114., 0.),
            Size::new(6., 100.),
            Size::new(6., 20.),
        ),
        (
            RawScrollbarOrientation::Left,
            Offset::new(0., 0.),
            Size::new(6., 100.),
            Size::new(6., 20.),
        ),
        (
            RawScrollbarOrientation::Bottom,
            Offset::new(0., 94.),
            Size::new(120., 6.),
            Size::new(24., 6.),
        ),
        (
            RawScrollbarOrientation::Top,
            Offset::new(0., 0.),
            Size::new(120., 6.),
            Size::new(24., 6.),
        ),
    ] {
        let axis = match orientation {
            RawScrollbarOrientation::Bottom | RawScrollbarOrientation::Top => Axis::Horizontal,
            _ => Axis::Vertical,
        };
        let viewport = axis.main_extent(track_size);
        let controller = ScrollController::new();
        controller
            .try_set_metrics_context(axis, false)
            .expect("free controller declares context");
        controller
            .update_extents(5. * viewport, viewport)
            .expect("free controller publishes");
        let mut bar = RawScrollbar::new(controller);
        bar.set_style(RawScrollbarStyle {
            orientation,
            thumb_visibility: Some(true),
            ..RawScrollbarStyle::default()
        });
        settle_bar(&mut bar);
        let geometry = bar.geometry(Size::new(120., 100.));
        assert!(geometry.visible);
        assert_eq!(geometry.track.origin, track_origin);
        assert_eq!(geometry.track.size, track_size);
        assert_eq!(geometry.thumb.size, thumb_size);
    }
}

#[test]
fn raw_scrollbar_reversed_and_empty_extents() {
    // A reversed metrics context mirrors the thumb: offset zero sits at
    // the track end.
    let controller = ScrollController::new();
    controller
        .try_set_metrics_context(Axis::Vertical, true)
        .expect("free controller declares context");
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    controller.jump_to(0.);
    // Flutter 3.41.7 widgets/scrollbar.dart: thumbVisibility: true. Thumb length
    // max(18, 100 * 100 / 500) = 20, travel 100 - 20 = 80, and the reversed
    // offset fraction 1 - 0 = 1 puts the thumb at 80.
    let mut bar = RawScrollbar::new(controller);
    bar.set_style(RawScrollbarStyle {
        thumb_visibility: Some(true),
        ..RawScrollbarStyle::default()
    });
    settle_bar(&mut bar);
    let geometry = bar.geometry(Size::new(120., 100.));
    assert!(geometry.visible);
    assert_eq!(geometry.thumb.origin.y, 80.);

    // Nothing scrollable means nothing painted and no input accepted.
    let controller = ScrollController::new();
    controller
        .try_set_metrics_context(Axis::Vertical, false)
        .expect("free controller declares context");
    controller
        .update_extents(0., 0.)
        .expect("free controller publishes");
    let mut bar = RawScrollbar::new(controller);
    assert!(!bar.geometry(Size::new(120., 100.)).visible);
    assert!(!bar.pointer_down(Size::new(120., 100.), Offset::new(116., 50.)));
    assert!(!bar.pointer_move(Size::new(120., 100.), Offset::new(116., 60.)));
    assert!(!bar.hit_test(Size::new(120., 100.), Offset::new(116., 50.)));
}

#[test]
fn raw_scrollbar_drag_track_and_replacement() {
    let controller = ScrollController::new();
    controller
        .try_set_metrics_context(Axis::Vertical, false)
        .expect("free controller declares context");
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    controller.jump_to(200.);
    // Flutter 3.41.7 widgets/scrollbar.dart: thumbVisibility: true, so the
    // thumb is hit-testable without a scroll or hover.
    let mut bar = shown_bar(controller.clone());
    let size = Size::new(120., 100.);
    let geometry = bar.geometry(size);
    // Thumb length 20, offset 200/400 -> thumb top 0.5 * 80 = 40.
    // Dragging the painted thumb to the track end reaches the max through
    // the same geometry paint used: no second formula.
    let thumb_point = Offset::new(
        geometry.thumb.origin.x + geometry.thumb.size.width * 0.5,
        geometry.thumb.origin.y + geometry.thumb.size.height * 0.5,
    );
    assert!(bar.hit_test(size, thumb_point));
    assert!(bar.pointer_down(size, thumb_point));
    assert!(bar.is_dragging());
    // Grab offset 50 - 40 = 10; the thumb's leading edge reaches the travel
    // end (80) with the pointer at 80 + 10 = 90.
    assert!(bar.pointer_move(size, Offset::new(116., 90.)));
    assert_eq!(controller.offset(), controller.max_offset());
    bar.pointer_up();
    assert!(!bar.is_dragging());

    // A track click above the thumb pages one viewport back.
    assert!(controller.jump_to(200.));
    assert!(bar.pointer_down(size, Offset::new(116., 5.)));
    assert_eq!(controller.offset(), 100.);
    assert!(!bar.is_dragging());

    // Replacement is structural: a new scrollbar owns the new handle and
    // the old one keeps driving its own controller in isolation.
    let other = ScrollController::new();
    other
        .try_set_metrics_context(Axis::Vertical, false)
        .expect("free controller declares context");
    other
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let other_bar = RawScrollbar::new(other.clone());
    assert!(controller.jump_to(50.));
    assert_eq!(bar.controller().offset(), 50.);
    assert_eq!(other_bar.controller().offset(), 0.);
    // Restyling drops an active drag rather than retargeting it. At offset
    // 50 the thumb top is 0.125 * 80 = 10, so the grab point is recomputed
    // from the current geometry to land on the thumb.
    let current = bar.geometry(size);
    let grab_again = Offset::new(
        current.thumb.origin.x + current.thumb.size.width * 0.5,
        current.thumb.origin.y + current.thumb.size.height * 0.5,
    );
    assert!(bar.pointer_down(size, grab_again));
    assert!(bar.is_dragging());
    bar.set_style(RawScrollbarStyle::default());
    assert!(!bar.is_dragging());
}

#[test]
fn two_dimensional_layout_materializes_window() {
    let mut view = grid_view();
    let layout = view
        .viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    // Twelve 30px columns and ten 20px rows; 90x60 shows the leading
    // window plus the default cache.
    assert_eq!(layout.content_size, Size::new(360., 200.));
    assert_eq!(view.scrollable().horizontal_controller().max_offset(), 270.);
    assert_eq!(view.scrollable().vertical_controller().max_offset(), 140.);
    assert_eq!(
        layout.hit_test(Offset::new(15., 10.)),
        Some(incular_widgets::ChildVicinity::new(0, 0))
    );
    assert!(
        layout
            .children
            .iter()
            .all(|child| child.constraints.max_width == 30.)
    );
}

#[test]
fn two_dimensional_diagonal_and_independent_bounds() {
    let mut view = grid_view();
    // Extents establish on first layout; deltas before that consume
    // nothing.
    view.viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    view.scrollable_mut()
        .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
    // A diagonal delta applies to both axes at once.
    let delta = view.apply_delta(Offset::new(45., 35.));
    assert_eq!(delta.horizontal.consumed, 45.);
    assert_eq!(delta.vertical.consumed, 35.);
    let scrolled = view
        .viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    assert!(
        scrolled
            .children
            .iter()
            .any(|child| child.vicinity.x_index > 0)
    );
    assert!(
        scrolled
            .children
            .iter()
            .any(|child| child.vicinity.y_index > 0)
    );
    // Each axis clamps independently: overshooting horizontal leaves the
    // vertical position untouched.
    view.scrollable().horizontal_controller().jump_to(10_000.);
    assert_eq!(view.scrollable().horizontal_controller().offset(), 270.);
    assert_eq!(view.scrollable().vertical_controller().offset(), 35.);
}

#[test]
fn two_dimensional_diagonal_behaviors() {
    // Free applies both components; the locking default keeps the
    // dominant axis (ties break to the main axis); weighted attenuates
    // the minor component.
    for (behavior, main, input, horizontal, vertical) in [
        (
            DiagonalDragBehavior::Free,
            Axis::Vertical,
            Offset::new(45., 35.),
            45.,
            35.,
        ),
        // Locking keeps the dominant axis; ties break to the main axis.
        (
            DiagonalDragBehavior::None,
            Axis::Vertical,
            Offset::new(45., 35.),
            45.,
            0.,
        ),
        (
            DiagonalDragBehavior::None,
            Axis::Horizontal,
            Offset::new(35., 35.),
            35.,
            0.,
        ),
        (
            DiagonalDragBehavior::None,
            Axis::Vertical,
            Offset::new(35., 45.),
            0.,
            45.,
        ),
        (
            DiagonalDragBehavior::Weighted,
            Axis::Vertical,
            Offset::new(45., 35.),
            35.15625,
            25.15625,
        ),
    ] {
        let mut view = grid_view();
        view.scrollable_mut().set_diagonal_drag_behavior(behavior);
        view.scrollable_mut().set_main_axis(main);
        view.viewport_mut()
            .layout(Size::new(90., 60.))
            .expect("free controller publishes");
        let delta = view.apply_delta(input);
        assert!((delta.horizontal.consumed - horizontal).abs() < 0.01);
        assert!((delta.vertical.consumed - vertical).abs() < 0.01);
    }
}

#[test]
fn two_dimensional_reversed_axes_anchor_end() {
    let mut view = grid_view();
    // Establish extents first: jumps before layout clamp to zero.
    view.viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    view.scrollable_mut()
        .set_axis_directions(AxisDirection::Left, AxisDirection::Up);
    assert_eq!(
        view.scrollable().axis_directions(),
        (AxisDirection::Left, AxisDirection::Up)
    );
    view.scrollable().horizontal_controller().jump_to(270.);
    view.scrollable().vertical_controller().jump_to(140.);
    let layout = view
        .viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    // Trailing anchors: the last column and row paint at the origin.
    let first = layout
        .children
        .iter()
        .find(|child| child.visible)
        .expect("visible reversed child");
    assert_eq!(first.vicinity, incular_widgets::ChildVicinity::new(9, 7));
    assert_eq!(first.paint_offset, Offset::new(0., 0.));
}

#[test]
fn two_dimensional_cache_resize_and_measure() {
    let mut view = grid_view();
    view.viewport_mut()
        .set_cache_extent(0., incular_widgets::CacheExtentStyle::Pixels);
    let uncached = view
        .viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    view.viewport_mut()
        .set_cache_extent(0.5, incular_widgets::CacheExtentStyle::Viewport);
    let cached = view
        .viewport_mut()
        .layout(Size::new(90., 60.))
        .expect("free controller publishes");
    // Half a viewport of cache on each side materializes more rows.
    assert!(cached.row_range.len() > uncached.row_range.len());

    // Resizing the viewport widens both ranges and shrinks both maxima.
    let resized = view
        .viewport_mut()
        .layout(Size::new(180., 120.))
        .expect("free controller publishes");
    assert_eq!(view.scrollable().horizontal_controller().max_offset(), 180.);
    assert_eq!(view.scrollable().vertical_controller().max_offset(), 80.);
    assert!(resized.row_range.len() > cached.row_range.len());

    // Measured extents feed back through revisions and shrink content.
    let row_revision = view.viewport().row_revision();
    let measured = view
        .viewport_mut()
        .layout_with_measure(Size::new(90., 60.), |vicinity, constraints| {
            Size::new(
                (10.0 + vicinity.x_index as f32).min(constraints.max_width),
                (8.0 + vicinity.y_index as f32).min(constraints.max_height),
            )
        })
        .expect("free controller publishes");
    assert!(view.viewport().row_revision() > row_revision);
    assert!(measured.content_size.width < 360.);
    assert!(measured.content_size.height < 200.);
}

#[test]
fn headless_2d_configuration_with_occupied_controller_changes_nothing() {
    // Construction and direction setters are local configuration:
    // building a headless model over an occupied controller, pointing
    // it elsewhere, dropping it — none of it touches the owner's
    // geometry, context, offset, revision, or notifications.
    use incular_config::{Axis, AxisDirection};
    let horizontal = ScrollController::new();
    horizontal
        .update_extents(300., 100.)
        .expect("free controller publishes");
    let (log, _guard) = {
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let logged = log.clone();
        let subscription = horizontal.add_listener(move |notification| {
            logged.borrow_mut().push(notification.kind);
            false
        });
        (log, subscription)
    };
    let lease = horizontal
        .try_attach(MetricOwner::of_tree(1))
        .expect("free axis attaches");
    let revision = horizontal.revision();
    log.borrow_mut().clear();
    let vertical = ScrollController::new();
    let mut scrollable = TwoDimensionalScrollable::new(horizontal.clone(), vertical.clone());
    scrollable.set_axis_directions(AxisDirection::Left, AxisDirection::Up);
    scrollable.set_main_axis(Axis::Horizontal);
    drop(scrollable);
    assert_eq!(horizontal.metrics().axis, Axis::Vertical);
    assert_eq!(
        horizontal.metrics().axis_direction,
        AxisDirection::Down,
        "configuration never reaches shared context"
    );
    assert_eq!(horizontal.content_extent(), 300.);
    assert_eq!(horizontal.viewport_extent(), 100.);
    assert_eq!(horizontal.revision(), revision);
    assert_eq!(horizontal.metric_owner(), Some(1));
    assert!(log.borrow().is_empty());
    assert!(lease.release());
}

#[test]
fn retained_reversed_directions_publish_through_layout() {
    // Direction configuration publishes with geometry at layout: before
    // the first layout the snapshots still describe the default
    // context, and after it each axis reports its configured direction
    // — coherently with the published extents.
    use incular_config::{Axis, AxisDirection};
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let mut viewport = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        }),
        horizontal.clone(),
        vertical.clone(),
        20.,
        30.,
    );
    viewport.set_axis_directions(AxisDirection::Left, AxisDirection::Up);
    assert_eq!(horizontal.metrics().axis, Axis::Vertical);
    let boxed: Widget = incular_widgets::SizedBox::from_dimensions(
        Some(100.),
        Some(100.),
        Some(Widget::from(viewport)),
    )
    .into();
    let mut tree = WidgetTree::new();
    tree.mount(Column::new(vec![boxed]).into())
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(horizontal.metrics().axis, Axis::Horizontal);
    assert_eq!(horizontal.metrics().axis_direction, AxisDirection::Left);
    assert_eq!(vertical.metrics().axis, Axis::Vertical);
    assert_eq!(vertical.metrics().axis_direction, AxisDirection::Up);
    assert_eq!(horizontal.content_extent(), 360.);
    assert_eq!(vertical.content_extent(), 200.);
}

#[test]
fn two_dimensional_axis_sharing_rejected_with_pair_intact() {
    // Each independent axis has clearly defined ownership: two retained
    // 2D viewports sharing the horizontal controller fail on the second
    // viewport — naming the first viewport's element — while the first
    // viewport's pair stays exactly intact on both axes. The never-laid-out
    // second vertical controller stays free.
    let horizontal = ScrollController::new();
    let first_vertical = ScrollController::new();
    let second_vertical = ScrollController::new();
    let view = |vertical: ScrollController| -> Widget {
        let viewport: Widget = TwoDimensionalViewport::new(
            TwoDimensionalChildDelegate::new(10, 12, |_| {
                Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
            }),
            horizontal.clone(),
            vertical,
            20.,
            30.,
        )
        .into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Column::new(vec![
                view(first_vertical.clone()),
                view(second_vertical.clone()),
            ])
            .into(),
        )
        .expect("mount defers attachment");
    let error = tree
        .layout(Constraints::tight(Size::new(100., 250.)))
        .unwrap_err();
    let kids = tree.children(root).expect("viewports").to_vec();
    assert_eq!(kids.len(), 2);
    let viewport_of =
        |sized: incular_widgets::internal::ElementId| tree.children(sized).expect("viewport")[0];
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, Some(viewport_of(kids[0])));
            assert_eq!(attempted, viewport_of(kids[1]));
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    // First pair intact on both axes; the second vertical never published.
    assert_eq!(horizontal.content_extent(), 360.);
    assert_eq!(horizontal.viewport_extent(), 100.);
    assert_eq!(horizontal.max_offset(), 260.);
    assert_eq!(first_vertical.content_extent(), 200.);
    assert_eq!(first_vertical.max_offset(), 100.);
    assert_eq!(second_vertical.max_offset(), 0.);
    assert_eq!(horizontal.metric_owner(), Some(tree.tree_id()));
    assert_eq!(first_vertical.metric_owner(), Some(tree.tree_id()));
    assert_eq!(second_vertical.metric_owner(), None);
}

#[test]
fn two_dimensional_pair_publication_is_atomic() {
    // The model helper validates both axes before writing either: with
    // the horizontal axis owned elsewhere the call fails leaving both
    // axes — extents, offsets, revisions — exactly as they were. The
    // layout entry enforces the same rule before measuring anything.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let scrollable = TwoDimensionalScrollable::new(horizontal.clone(), vertical.clone());
    scrollable
        .update_extents(300., 100., 360., 200.)
        .expect("free pair publishes");
    assert!(horizontal.jump_to(20.));
    let horizontal_revision = horizontal.revision();
    let vertical_revision = vertical.revision();
    // Own the SECOND axis: without pair validation the horizontal write
    // would land before the vertical rejection — a partial publication.
    let lease = vertical
        .try_attach(MetricOwner::of_tree(7))
        .expect("free axis attaches");
    let error = scrollable.update_extents(50., 50., 60., 60.).unwrap_err();
    assert_eq!(error.owner_tree(), Some(7));
    assert_eq!(horizontal.content_extent(), 300.);
    assert_eq!(horizontal.viewport_extent(), 100.);
    assert_eq!(horizontal.offset(), 20.);
    assert_eq!(horizontal.revision(), horizontal_revision);
    assert_eq!(vertical.content_extent(), 360.);
    assert_eq!(vertical.viewport_extent(), 200.);
    assert_eq!(vertical.revision(), vertical_revision);
    assert!(lease.release());
    scrollable
        .update_extents(50., 50., 60., 60.)
        .expect("freed pair publishes");
    assert_eq!(horizontal.content_extent(), 50.);
    assert_eq!(vertical.content_extent(), 60.);
    // Same rule through the layout entry: an owned axis fails before any
    // measurement or child work.
    let mut viewport = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(10, 12, Some),
        horizontal.clone(),
        vertical.clone(),
        20.,
        30.,
    );
    let owned = horizontal
        .try_attach(MetricOwner::of_tree(9))
        .expect("free axis attaches");
    let error = match viewport.layout(Size::new(90., 60.)) {
        Ok(_) => panic!("owned axis refuses 2D layout"),
        Err(error) => error,
    };
    assert_eq!(error.owner_tree(), Some(9));
    assert_eq!(horizontal.content_extent(), 50.);
    assert_eq!(vertical.content_extent(), 60.);
    assert!(owned.release());
    viewport
        .layout(Size::new(90., 60.))
        .expect("freed axes lay out");
    assert_eq!(horizontal.content_extent(), 360.);
}

#[test]
fn two_dimensional_axis_replacement_reuses_the_unchanged_axis() {
    // Swapping only the vertical controller acquires just the newcomer:
    // the horizontal lease keeps its identity, geometry, and open
    // activity; the replaced-away vertical tenure ends; the new pair
    // drives with fresh geometry.
    let horizontal = ScrollController::new();
    let first_vertical = ScrollController::new();
    let second_vertical = ScrollController::new();
    let horizontal_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let vertical_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_horizontal = horizontal_ends.clone();
    let counted_vertical = vertical_ends.clone();
    let _horizontal_subscription = horizontal.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_horizontal.set(counted_horizontal.get() + 1);
        }
        false
    });
    let _vertical_subscription = first_vertical.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_vertical.set(counted_vertical.get() + 1);
        }
        false
    });
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = |vertical: ScrollController| -> Widget {
        let viewport: Widget =
            TwoDimensionalViewport::new(delegate(), horizontal.clone(), vertical, 20., 30.).into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(view(first_vertical.clone()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(first_vertical.begin_activity());
    let horizontal_attachment = horizontal.attachment_id().expect("H owned");
    assert_eq!(horizontal.max_offset(), 260.);
    assert_eq!(first_vertical.max_offset(), 100.);
    tree.update(root, view(second_vertical.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    // Unchanged axis untouched: same lease, same geometry, still open,
    // no End delivered.
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(horizontal.max_offset(), 260.);
    assert!(!horizontal.begin_activity());
    assert_eq!(horizontal_ends.get(), 0);
    // Replaced-away vertical tenure ended; the newcomer drives fresh.
    assert_eq!(first_vertical.metric_owner(), None);
    assert_eq!(vertical_ends.get(), 1);
    assert_eq!(first_vertical.max_offset(), 100.);
    assert_eq!(second_vertical.metric_owner(), Some(tree.tree_id()));
    assert_eq!(second_vertical.max_offset(), 100.);
    assert!(horizontal.end_activity());
    assert!(
        !first_vertical.end_activity(),
        "transfer already closed the replaced-away tenure"
    );
}

#[test]
fn two_dimensional_measure_callback_cannot_disturb_ownership() {
    // Application measurement callbacks run between the convergence
    // pair's publications — yet hold clones only, so an ownership grab
    // mid-layout fails and the layout still completes with exact
    // geometry on the live pair.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let conflicts = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let conflicts_for_builder = conflicts.clone();
    let horizontal_for_builder = horizontal.clone();
    let delegate = TwoDimensionalChildDelegate::new(10, 12, move |vicinity| {
        if vicinity.x_index == 0 && vicinity.y_index == 0 {
            match horizontal_for_builder.try_attach(MetricOwner::of_tree(77)) {
                Ok(_) => panic!("owned axis refuses mid-layout claims"),
                Err(conflict) => {
                    assert_eq!(
                        Some(conflict.owner_tree()),
                        horizontal_for_builder.metric_owner()
                    );
                    conflicts_for_builder.set(conflicts_for_builder.get() + 1);
                }
            }
        }
        Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
    });
    let mut tree = WidgetTree::new();
    let viewport: Widget =
        TwoDimensionalViewport::new(delegate, horizontal.clone(), vertical.clone(), 20., 30.)
            .into();
    let boxed: Widget =
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into();
    tree.mount(Column::new(vec![boxed]).into())
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout succeeds despite the grab attempt");
    assert!(conflicts.get() > 0, "builder ran during layout");
    assert_eq!(horizontal.content_extent(), 360.);
    assert_eq!(vertical.content_extent(), 200.);
    assert_eq!(horizontal.metric_owner(), Some(tree.tree_id()));
}

#[test]
fn two_dimensional_rejected_layout_preserves_axis_context() {
    // Geometry authority includes the axis context consumers use to
    // interpret metrics: a rejected layout returns before touching it,
    // so later snapshots still describe the default context — while a
    // successful layout updates it as before (proving the channel; no
    // configuration setter runs in between, so the layout owns the
    // change).
    use incular_config::{Axis, AxisDirection};
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    assert_eq!(horizontal.metrics().axis, Axis::Vertical);
    let lease = horizontal
        .try_attach(MetricOwner::of_tree(3))
        .expect("free axis attaches");
    let mut viewport = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(10, 12, Some),
        horizontal.clone(),
        vertical.clone(),
        20.,
        30.,
    );
    let error = match viewport.layout(Size::new(90., 60.)) {
        Ok(_) => panic!("owned axis refuses 2D layout"),
        Err(error) => error,
    };
    assert_eq!(error.owner_tree(), Some(3));
    assert_eq!(horizontal.metrics().axis, Axis::Vertical);
    assert_eq!(
        horizontal.metrics().axis_direction,
        AxisDirection::Down,
        "rejected layout leaves axis context untouched"
    );
    assert_eq!(vertical.metrics().axis, Axis::Vertical);
    assert!(lease.release());
    viewport
        .layout(Size::new(90., 60.))
        .expect("freed axes lay out");
    assert_eq!(horizontal.metrics().axis, Axis::Horizontal);
    assert_eq!(
        horizontal.metrics().axis_direction,
        AxisDirection::Right,
        "successful layout updates axis context"
    );
}

#[test]
fn two_dimensional_layout_panic_preserves_the_pair_for_retry() {
    // A panic inside 2D layout unwinds with the attachment pair
    // preserved: owner slots still name this tree, identities unchanged,
    // open activities untouched — no silent teardown fired, no claim
    // orphaned. A retry reuses the pair with no duplicates and no
    // cancelled tenures.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let healthy = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let panicking = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| -> Option<Widget> {
            panic!("application child builder failure")
        })
    };
    let view = |delegate: TwoDimensionalChildDelegate<Widget>| -> Widget {
        let viewport: Widget =
            TwoDimensionalViewport::new(delegate, horizontal.clone(), vertical.clone(), 20., 30.)
                .into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(view(healthy()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    let horizontal_attachment = horizontal.attachment_id().expect("H owned");
    let vertical_attachment = vertical.attachment_id().expect("V owned");
    // The mounted child builder itself is contained. Deliberately fail
    // from the framework's reporter, outside that recovery boundary.
    tree.update(root, view(panicking())).expect("update");
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        incular_core::FlutterError::with_error_handler(
            |details| {
                assert_eq!(
                    details.summary().as_str(),
                    "application child builder failure"
                );
                panic!("application error reporter failed");
            },
            || tree.layout(Constraints::tight(Size::new(100., 100.))),
        )
    }));
    assert_eq!(
        outcome.unwrap_err().downcast_ref::<&str>().copied(),
        Some("application error reporter failed"),
    );
    // Pair preserved across the unwind: same owners, same identities,
    // activities still open — nothing torn down, nothing orphaned.
    assert_eq!(horizontal.metric_owner(), Some(tree.tree_id()));
    assert_eq!(vertical.metric_owner(), Some(tree.tree_id()));
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(vertical.attachment_id(), Some(vertical_attachment));
    assert!(
        !horizontal.begin_activity() && !vertical.begin_activity(),
        "open tenures survive the unwind"
    );
    // Retry with a healthy delegate re-measures fully, reuses the pair,
    // and republishes both axes.
    tree.update(root, view(healthy())).expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("retry layout");
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(vertical.attachment_id(), Some(vertical_attachment));
    assert_eq!(horizontal.content_extent(), 360.);
    assert_eq!(horizontal.viewport_extent(), 100.);
    assert_eq!(horizontal.max_offset(), 260.);
    assert_eq!(vertical.max_offset(), 100.);
    // No duplicate attachments: a probe claim is still rejected, and the
    // surviving tenures close normally.
    let mut probe = WidgetTree::new();
    probe
        .mount(view(healthy()))
        .expect("mount defers attachment");
    match probe
        .layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap_err()
    {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner: _,
            attempted: _,
        } => assert_eq!(owner_tree, tree.tree_id()),
        other => panic!("unexpected failure: {other:?}"),
    }
    assert!(horizontal.end_activity());
    assert!(vertical.end_activity());
}

#[test]
fn two_dimensional_full_swap_moves_both_leases_silently() {
    // `[H, V]` to `[V, H]` reuses both stored leases by controller
    // identity — no acquisition, no detach, no notifications — with each
    // handle now driving the other axis. Activities continue undisturbed
    // and the following layout refreshes axis context coherently.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let horizontal_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let vertical_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_horizontal = horizontal_ends.clone();
    let counted_vertical = vertical_ends.clone();
    let _horizontal_subscription = horizontal.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_horizontal.set(counted_horizontal.get() + 1);
        }
        false
    });
    let _vertical_subscription = vertical.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_vertical.set(counted_vertical.get() + 1);
        }
        false
    });
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = |h: ScrollController, v: ScrollController| -> Widget {
        let viewport: Widget = TwoDimensionalViewport::new(delegate(), h, v, 20., 30.).into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(view(horizontal.clone(), vertical.clone()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    let horizontal_attachment = horizontal.attachment_id().expect("H owned");
    let vertical_attachment = vertical.attachment_id().expect("V owned");
    tree.update(root, view(vertical.clone(), horizontal.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    // Same handles, swapped positions: no detach ran on either tenure.
    assert_eq!(vertical.attachment_id(), Some(vertical_attachment));
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(horizontal_ends.get(), 0);
    assert_eq!(vertical_ends.get(), 0);
    assert!(!horizontal.begin_activity() && !vertical.begin_activity());
    // Each controller now carries its new axis geometry with the
    // matching axis context — the following layout refreshed both
    // coherently after the silent move.
    use incular_config::Axis;
    assert_eq!(vertical.content_extent(), 360.);
    assert_eq!(vertical.viewport_extent(), 100.);
    assert_eq!(vertical.metrics().axis, Axis::Horizontal);
    assert_eq!(horizontal.content_extent(), 200.);
    assert_eq!(horizontal.viewport_extent(), 100.);
    assert_eq!(horizontal.metrics().axis, Axis::Vertical);
    assert_eq!(horizontal.metric_owner(), Some(tree.tree_id()));
    assert_eq!(vertical.metric_owner(), Some(tree.tree_id()));
    assert!(horizontal.end_activity());
    assert!(vertical.end_activity());
}

#[test]
fn two_dimensional_duplicate_assignment_fails_without_mutation() {
    // One controller cannot drive both axes: assigning a free handle to
    // both fails on the second axis and leaves the stored pair — lease
    // identities, geometry, activities — exactly as it was, with the
    // duplicate handle free again.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let duplicate = ScrollController::new();
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = |h: ScrollController, v: ScrollController| -> Widget {
        let viewport: Widget = TwoDimensionalViewport::new(delegate(), h, v, 20., 30.).into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(view(horizontal.clone(), vertical.clone()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    let horizontal_attachment = horizontal.attachment_id().expect("H owned");
    let vertical_attachment = vertical.attachment_id().expect("V owned");
    tree.update(root, view(duplicate.clone(), duplicate.clone()))
        .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap_err();
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: _,
        } => {
            // The horizontal newcomer released itself on the vertical
            // failure, so no same-tree lease names it.
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, None);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(vertical.attachment_id(), Some(vertical_attachment));
    assert_eq!(horizontal.max_offset(), 260.);
    assert_eq!(vertical.max_offset(), 100.);
    assert!(!horizontal.begin_activity());
    assert_eq!(duplicate.metric_owner(), None);
    // Repair with the original pair reuses both leases.
    tree.update(root, view(horizontal.clone(), vertical.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert!(horizontal.end_activity());
}

#[test]
fn two_dimensional_foreign_axis_conflict_preserves_the_pair() {
    // An axis owned abroad fails the whole claim with the foreign tree
    // named — the live pair (identities, geometry, activities) is
    // untouched and repair resumes normally.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let abroad = ScrollController::new();
    let mut foreign = WidgetTree::new();
    let abroad_viewport: Widget = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        }),
        abroad.clone(),
        ScrollController::new(),
        20.,
        30.,
    )
    .into();
    let abroad_boxed: Widget =
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(abroad_viewport))
            .into();
    foreign
        .mount(abroad_boxed)
        .expect("mount defers attachment");
    foreign
        .layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = |h: ScrollController, v: ScrollController| -> Widget {
        let viewport: Widget = TwoDimensionalViewport::new(delegate(), h, v, 20., 30.).into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    assert_ne!(foreign.tree_id(), tree.tree_id());
    let root = tree
        .mount(view(horizontal.clone(), vertical.clone()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    let horizontal_attachment = horizontal.attachment_id().expect("H owned");
    let vertical_attachment = vertical.attachment_id().expect("V owned");
    tree.update(root, view(abroad.clone(), vertical.clone()))
        .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap_err();
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: _,
        } => {
            assert_eq!(owner_tree, foreign.tree_id());
            assert_eq!(owner, None);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert_eq!(vertical.attachment_id(), Some(vertical_attachment));
    assert_eq!(horizontal.max_offset(), 260.);
    assert!(!horizontal.begin_activity() && !vertical.begin_activity());
    tree.update(root, view(horizontal.clone(), vertical.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(horizontal.attachment_id(), Some(horizontal_attachment));
    assert!(horizontal.end_activity());
    assert!(vertical.end_activity());
}

#[test]
fn two_dimensional_reentrant_attach_during_replacement_end_survives() {
    // During a replaced axis's End, a listener attaches the freed
    // controller and begins fresh — the transfer's trailing state
    // cancels nothing the listener starts.
    let horizontal = ScrollController::new();
    let outgoing = ScrollController::new();
    let incoming = ScrollController::new();
    let mut tree = WidgetTree::new();
    let tree_id = tree.tree_id();
    let reattached = std::rc::Rc::new(std::cell::RefCell::new(None));
    let reattached_for_listener = reattached.clone();
    let outgoing_for_listener = outgoing.clone();
    let _subscription = outgoing.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End
            && reattached_for_listener.borrow().is_none()
        {
            let handle = outgoing_for_listener
                .try_attach(incular_scroll::MetricOwner::of_tree(tree_id))
                .expect("tenure released before End");
            assert!(outgoing_for_listener.begin_activity());
            *reattached_for_listener.borrow_mut() = Some(handle);
        }
        false
    });
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = |h: ScrollController, v: ScrollController| -> Widget {
        let viewport: Widget = TwoDimensionalViewport::new(delegate(), h, v, 20., 30.).into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let root = tree
        .mount(view(horizontal.clone(), outgoing.clone()))
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(outgoing.begin_activity());
    tree.update(root, view(horizontal.clone(), incoming.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    // The listener's tenure on the replaced-away controller is live and
    // open; the viewport's new axis drives with a fresh lease.
    let handle = reattached
        .borrow_mut()
        .take()
        .expect("listener attached during transfer End");
    assert_eq!(outgoing.metric_owner(), Some(tree_id));
    assert_eq!(outgoing.attachment_id(), Some(handle.id()));
    assert!(!outgoing.begin_activity());
    assert_eq!(incoming.metric_owner(), Some(tree_id));
    assert_eq!(horizontal.metric_owner(), Some(tree_id));
    drop(_subscription);
    assert!(handle.release());
    assert!(outgoing.end_activity());
    assert_eq!(outgoing.metric_owner(), None);
}

#[test]
fn two_dimensional_teardown_releases_both_axes() {
    // Unmount detaches the pair with an End per open tenure; dropping a
    // tree with a live pair tears both down silently — and both
    // controllers remount cleanly afterward.
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let horizontal_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let vertical_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_horizontal = horizontal_ends.clone();
    let counted_vertical = vertical_ends.clone();
    let _horizontal_subscription = horizontal.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_horizontal.set(counted_horizontal.get() + 1);
        }
        false
    });
    let _vertical_subscription = vertical.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_vertical.set(counted_vertical.get() + 1);
        }
        false
    });
    let delegate = || {
        TwoDimensionalChildDelegate::new(10, 12, |_| {
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        })
    };
    let view = || -> Widget {
        let viewport: Widget =
            TwoDimensionalViewport::new(delegate(), horizontal.clone(), vertical.clone(), 20., 30.)
                .into();
        incular_widgets::SizedBox::from_dimensions(Some(100.), Some(100.), Some(viewport)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Column::new(vec![view()]).into())
        .expect("mount defers attachment");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(horizontal_ends.get(), 1);
    assert_eq!(vertical_ends.get(), 1);
    assert_eq!(horizontal.metric_owner(), None);
    assert_eq!(vertical.metric_owner(), None);
    // Drop path: a live pair tears down silently mid-activity.
    let mut second = WidgetTree::new();
    second.mount(view()).expect("mount defers attachment");
    second
        .layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    drop(second);
    assert_eq!(horizontal.metric_owner(), None);
    assert_eq!(vertical.metric_owner(), None);
    assert_eq!(horizontal_ends.get(), 1);
    assert_eq!(vertical_ends.get(), 1);
    assert!(horizontal.begin_activity());
    assert!(vertical.begin_activity());
    assert!(horizontal.end_activity());
    assert!(vertical.end_activity());
}

#[test]
fn raw_thumb_drag_brackets_one_activity() {
    // One thumb press opens one activity: Start on down, plain Updates
    // on moves (never duplicate starts), End on release — through
    // production pointer dispatch with exact ordering.
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    let thumb_center = Offset::new(116., 12.);
    assert!(bar.pointer_down(size, thumb_center));
    assert!(bar.is_dragging());
    assert!(bar.pointer_move(size, Offset::new(116., 38.)));
    let mid = controller.offset();
    assert!(mid > 0. && mid < controller.max_offset());
    assert!(bar.pointer_move(size, Offset::new(116., 76.)));
    assert!(controller.offset() > mid);
    bar.pointer_up();
    assert!(!bar.is_dragging());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, Update, End],
        "one bracket around plain moves"
    );
}

#[test]
fn raw_pointer_down_without_movement() {
    // Press and release with no movement still brackets honestly:
    // Start then End, no Update, no offset change.
    use incular_scroll::ScrollNotificationType::{End, Start};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    bar.pointer_up();
    assert_eq!(events.borrow().as_slice(), &[Start, End]);
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn raw_track_click_stays_programmatic() {
    // A track click pages programmatically: it opens no drag of its own,
    // and the stray release emits nothing. The page move itself is a
    // changed jump, which Flutter brackets as Start, Update, End
    // (scroll_position_with_single_context.dart:197-206; scroll-005).
    // Flutter's `handleTrackTapDown` animates the page with `moveTo` over
    // 100ms (widgets/scrollbar.dart:1846-1881), which brackets the same way.
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 90.)));
    assert!(!bar.is_dragging());
    bar.pointer_up();
    assert_eq!(controller.offset(), 100.);
    assert_eq!(events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn raw_replacement_mid_drag_ends_old_bracket() {
    // The bracket belongs to the held controller: moves keep driving it
    // after the viewport swaps away, and release ends its activity —
    // never the replacement's.
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let replacement = ScrollController::new();
    replacement
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let old_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let new_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_old = old_ends.clone();
    let counted_new = new_ends.clone();
    let _old_subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_old.set(counted_old.get() + 1);
        }
        false
    });
    let _new_subscription = replacement.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_new.set(counted_new.get() + 1);
        }
        false
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    // Viewport swaps to the replacement; the model still holds the old.
    assert!(bar.pointer_move(size, Offset::new(116., 50.)));
    assert!(controller.offset() > 0.);
    assert_eq!(replacement.offset(), 0.);
    bar.pointer_up();
    assert_eq!(old_ends.get(), 1);
    assert_eq!(new_ends.get(), 0);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
    assert!(replacement.begin_activity());
    assert!(replacement.end_activity());
}

#[test]
fn raw_style_change_ends_dropped_drag() {
    // Restyling drops the drag rather than retargeting it — and the
    // dropped bracket still closes exactly once; the later release is
    // silent.
    use incular_scroll::ScrollNotificationType::End;
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    assert!(bar.pointer_move(size, Offset::new(116., 50.)));
    bar.set_style(RawScrollbarStyle::default());
    assert!(!bar.is_dragging());
    assert_eq!(ends.get(), 1);
    bar.pointer_up();
    assert_eq!(ends.get(), 1, "no second End from the stray release");
}

#[test]
fn raw_dropped_mid_drag_model_aborts_silently() {
    // A dropped mid-drag model never delivers pointer-up: silent abort
    // clears the bracket so the next gesture starts fresh.
    use incular_scroll::ScrollNotificationType::End;
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    drop(bar);
    assert_eq!(ends.get(), 0, "model drop stays silent");
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
    assert_eq!(ends.get(), 1);
}

#[test]
fn raw_press_during_open_activity_takes_over_silently() {
    // A thumb press during an open bracket takes ownership without a
    // duplicate Start; moves publish plain Updates and release closes
    // the continued bracket exactly once.
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    assert!(controller.begin_activity());
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    assert!(bar.pointer_move(size, Offset::new(116., 50.)));
    assert!(controller.offset() > 0.);
    bar.pointer_up();
    assert_eq!(events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn raw_takeover_mid_drag_stays_silent_on_release() {
    // Another bracket taking over mid-drag retires the drag's token: the
    // stale movement is ignored, release emits nothing, and the newer activity stays open.
    use incular_scroll::ScrollNotificationType::{End, Start};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    assert!(controller.end_activity());
    assert!(controller.begin_activity());
    assert!(!bar.pointer_move(size, Offset::new(116., 50.)));
    assert_eq!(
        controller.offset(),
        0.,
        "the retired press cannot move the new activity"
    );
    bar.pointer_up();
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, End, Start],
        "stale release adds no End"
    );
    assert!(!controller.begin_activity(), "newer bracket still open");
    assert!(controller.end_activity());
}

#[test]
fn raw_reentrant_start_listener_takes_over_quietly() {
    // A Start listener taking ownership mid-press bumps the generation
    // without emitting. The retired pointer cannot move or finish that
    // activity, but the listener's live handle can finish it once.
    use incular_scroll::ScrollNotificationType::{End, Start};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller_for_listener = controller.clone();
    let taken_handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let taken_for_listener = taken_handle.clone();
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == Start && taken_for_listener.borrow().is_none() {
                // Retained: a dropped takeover would abort the bracket it
                // just took. The drag's own release stays silent below.
                *taken_for_listener.borrow_mut() = Some(
                    controller_for_listener
                        .start_owned_activity(incular_scroll::ActivityOrigin::Scrollbar),
                );
            }
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    assert!(!bar.pointer_move(size, Offset::new(116., 50.)));
    assert_eq!(
        controller.offset(),
        0.,
        "the retired press cannot move the new activity"
    );
    bar.pointer_up();
    // The press token went stale at takeover, so release stayed silent;
    // the retained takeover token still owns the open bracket. (The
    // subscription stays: it only takes over once, on Start.)
    assert_eq!(events.borrow().as_slice(), &[Start]);
    let taken = taken_handle
        .borrow_mut()
        .take()
        .expect("listener retained its takeover");
    assert!(!controller.begin_activity());
    assert!(taken.is_current(), "retained takeover is current");
    assert!(taken.finish());
    assert_eq!(events.borrow().as_slice(), &[Start, End]);
}

#[test]
fn raw_reentrant_end_listener_begins_fresh() {
    // An End listener starting a fresh owned activity during release
    // observes a free bracket and keeps it: the fresh Start follows the
    // drag's End and stays open past cleanup.
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller_for_listener = controller.clone();
    let taken_handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let taken_for_listener = taken_handle.clone();
    let settled = std::rc::Rc::new(std::cell::Cell::new(false));
    let settled_for_listener = settled.clone();
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == End
                && !settled_for_listener.get()
                && taken_for_listener.borrow().is_none()
            {
                // Retained for the same reason: the fresh bracket must
                // outlive the dispatch that opened it.
                *taken_for_listener.borrow_mut() = Some(
                    controller_for_listener
                        .start_owned_activity(incular_scroll::ActivityOrigin::Scrollbar),
                );
            }
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    assert!(bar.pointer_move(size, Offset::new(116., 50.)));
    bar.pointer_up();
    // The subscription stays to record the final End below; its
    // once-guard prevents a second takeover.
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, End, Start],
        "fresh bracket opens inside release"
    );
    let taken = taken_handle
        .borrow_mut()
        .take()
        .expect("listener retained its fresh bracket");
    assert!(!controller.begin_activity(), "fresh bracket survives");
    // Settle before finishing: the closing End must not re-arm the
    // once-guard emptied by the take above.
    settled.set(true);
    assert!(taken.finish());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, Update, End, Start, End]
    );
}

#[test]
fn raw_clone_mid_drag_does_not_cancel_original_bracket() {
    // Structural exclusivity: cloning a mid-drag scrollbar must not
    // create a second cleanup owner — dropping the clone leaves the
    // original bracket open and silent, and the drag still closes
    // exactly once on release.
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    assert!(bar.pointer_down(size, Offset::new(116., 12.)));
    let clone = bar.clone();
    drop(clone);
    assert!(
        !controller.begin_activity(),
        "cloned cleanup owns nothing: original bracket stays open"
    );
    assert!(bar.pointer_move(size, Offset::new(116., 50.)));
    bar.pointer_up();
    assert_eq!(events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn raw_start_panic_releases_claim_without_stranding() {
    // The token commits before Start dispatches: a listener panicking
    // through Start unwinds through the live token, which aborts the
    // claimed bracket instead of stranding an open flag no token owns.
    let controller = ScrollController::new();
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let panicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let panicked_for_listener = panicked.clone();
    let subscription = controller.add_listener(move |notification| {
        use incular_scroll::ScrollNotificationType::Start;
        if notification.kind == Start && !panicked_for_listener.get() {
            panicked_for_listener.set(true);
            panic!("listener unwinds through Start");
        }
        false
    });
    let size = Size::new(120., 100.);
    let mut bar = shown_bar(controller.clone());
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bar.pointer_down(size, Offset::new(116., 12.))
    }));
    assert!(outcome.is_err(), "listener panic propagates");
    assert!(panicked.get());
    drop(subscription);
    assert_eq!(controller.current_activity_id(), None);
    assert!(controller.begin_activity(), "no stuck bracket after unwind");
    assert!(controller.end_activity());
}

#[test]
fn two_dimensional_delegate_and_constraints() {
    // from_rows derives counts from the grid shape.
    let delegate =
        incular_widgets::TwoDimensionalChildDelegate::from_rows(vec![vec![1, 2], vec![3, 4]]);
    assert_eq!(delegate.row_count(), 2);
    assert_eq!(delegate.column_count(), 2);
    assert_eq!(
        incular_widgets::TwoDimensionalChildDelegate::new(10, 12, Some).row_count(),
        10
    );
    // Negative constraint extents floor at zero.
    let constraints = TwoDimensionalConstraints::new(-5., 10.);
    assert_eq!(constraints.biggest(), Size::new(0., 10.));
    assert_eq!(
        TwoDimensionalConstraints::new(30., 20.).constrain(Size::new(100., 100.)),
        Size::new(30., 20.)
    );
}

/// Alpha of the first painted scrollbar fill, or `None` when hidden.
fn painted_alpha(tree: &mut WidgetTree, now: Instant) -> Option<u8> {
    tree.update_compositor(now).expect("compositor");
    scrollbar_rect_fills(tree)
        .first()
        .map(|(_, color)| color.alpha)
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn mount_list(tree: &mut WidgetTree, controller: &ScrollController) {
    mount_tight(
        tree,
        incular_widgets::ListView::new(rows(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
}

#[test]
fn overlay_scrollbar_reveals_on_scroll_and_fades_out_after_the_timer() {
    // Flutter 3.41.7 widgets/scrollbar.dart RawScrollbarState: with
    // thumbVisibility null the thumb is hidden at rest, a scroll
    // notification fades it in over _kScrollbarFadeDuration (300 ms) and the
    // end of the scroll starts a _kScrollbarTimeToFade (600 ms) timer that
    // fades it out again over another 300 ms (Curves.fastOutSlowIn).
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_list(&mut tree, &controller);
    let t0 = Instant::now();
    tree.pump_scrollbar_fades(t0);
    tree.pump_scrollbar_fades(t0 + ms(1_000));
    assert_eq!(painted_alpha(&mut tree, t0), None, "hidden at rest");
    assert!(
        !tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)),
        "a transparent scrollbar cannot be pressed"
    );

    assert!(tree.scroll_at(Offset::new(50., 50.), Offset::new(0., 20.)));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let t1 = t0 + ms(2_000);
    assert!(
        tree.pump_scrollbar_fades(t1),
        "a fade in flight keeps requesting frames"
    );
    assert_eq!(painted_alpha(&mut tree, t1), None, "fade starts at zero");
    tree.pump_scrollbar_fades(t1 + ms(150));
    let half = painted_alpha(&mut tree, t1).expect("partly faded in");
    tree.pump_scrollbar_fades(t1 + ms(300));
    let full = painted_alpha(&mut tree, t1).expect("fully faded in");
    assert!(half > 0 && half < full, "{half} not between 0 and {full}");

    // Held for timeToFade after the scroll ended, then fading out.
    tree.pump_scrollbar_fades(t1 + ms(599));
    assert_eq!(painted_alpha(&mut tree, t1), Some(full));
    tree.pump_scrollbar_fades(t1 + ms(750));
    let fading = painted_alpha(&mut tree, t1).expect("still partly visible");
    assert!(fading < full, "{fading} should be fading from {full}");
    tree.pump_scrollbar_fades(t1 + ms(900));
    assert_eq!(painted_alpha(&mut tree, t1), None, "faded out");
    assert!(
        !tree.pump_scrollbar_fades(t1 + ms(1_000)),
        "settled: no more frames requested"
    );
}

#[test]
fn overlay_scrollbar_hover_holds_it_in_view_until_the_pointer_leaves() {
    // handleHover brings the scrollbar into view and cancels the fade timer;
    // handleHoverExit restarts it.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_list(&mut tree, &controller);
    let t0 = Instant::now();
    tree.pump_scrollbar_fades(t0);
    assert_eq!(painted_alpha(&mut tree, t0), None);

    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 10.)));
    tree.pump_scrollbar_fades(t0 + ms(100));
    tree.pump_scrollbar_fades(t0 + ms(400));
    let full = painted_alpha(&mut tree, t0).expect("hover reveals it");
    // Far longer than timeToFade, and still held.
    tree.pump_scrollbar_fades(t0 + ms(5_000));
    assert_eq!(painted_alpha(&mut tree, t0), Some(full));

    // Leaving restarts the 600 ms timer, then the 300 ms fade.
    tree.scrollbar_pointer(PointerPhase::Move, Offset::new(20., 50.));
    tree.pump_scrollbar_fades(t0 + ms(6_000));
    tree.pump_scrollbar_fades(t0 + ms(6_599));
    assert_eq!(painted_alpha(&mut tree, t0), Some(full));
    tree.pump_scrollbar_fades(t0 + ms(6_900));
    tree.pump_scrollbar_fades(t0 + ms(6_901));
    assert_eq!(painted_alpha(&mut tree, t0), None);
}

#[test]
fn overlay_scrollbar_thumb_press_holds_it_until_release() {
    // handleThumbPressStart cancels the timer and keeps the scrollbar shown
    // for the whole drag; handleThumbPressEnd restarts timeToFade.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_list(&mut tree, &controller);
    let t0 = Instant::now();
    tree.pump_scrollbar_fades(t0);
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 10.)));
    tree.pump_scrollbar_fades(t0 + ms(10));
    tree.pump_scrollbar_fades(t0 + ms(310));
    let full = painted_alpha(&mut tree, t0).expect("revealed by hover");

    assert!(tree.scrollbar_pointer(PointerPhase::Down, Offset::new(96., 10.)));
    assert!(tree.scrollbar_pointer(PointerPhase::Move, Offset::new(96., 30.)));
    tree.pump_scrollbar_fades(t0 + ms(400));
    tree.pump_scrollbar_fades(t0 + ms(10_000));
    assert_eq!(
        painted_alpha(&mut tree, t0),
        Some(full),
        "held for the whole drag"
    );

    assert!(tree.scrollbar_pointer(PointerPhase::Up, Offset::new(96., 30.)));
    tree.pump_scrollbar_fades(t0 + ms(11_000));
    tree.pump_scrollbar_fades(t0 + ms(11_599));
    assert_eq!(painted_alpha(&mut tree, t0), Some(full));
    tree.pump_scrollbar_fades(t0 + ms(11_900));
    tree.pump_scrollbar_fades(t0 + ms(11_901));
    assert_eq!(painted_alpha(&mut tree, t0), None);
}

#[test]
fn overlay_scrollbar_with_thumb_visibility_never_fades_out() {
    let controller = ScrollController::new();
    controller.set_scrollbar_thumb_visibility(true);
    let mut tree = WidgetTree::new();
    mount_list(&mut tree, &controller);
    let t0 = Instant::now();
    tree.pump_scrollbar_fades(t0);
    assert_eq!(painted_alpha(&mut tree, t0), None, "fades in, not instant");
    tree.pump_scrollbar_fades(t0 + ms(300));
    let full = painted_alpha(&mut tree, t0).expect("faded in");
    assert!(controller.jump_to(30.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.pump_scrollbar_fades(t0 + ms(400));
    tree.pump_scrollbar_fades(t0 + ms(60_000));
    assert_eq!(painted_alpha(&mut tree, t0), Some(full));
}

#[test]
fn raw_scrollbar_fade_follows_scroll_hover_and_timer() {
    use incular_widgets::PointerDeviceKind;
    let controller = ScrollController::new();
    controller
        .try_set_metrics_context(Axis::Vertical, false)
        .expect("free controller declares context");
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let size = Size::new(120., 100.);
    let mut bar = RawScrollbar::new(controller.clone());
    let t0 = Instant::now();
    bar.tick(t0);
    assert_eq!(bar.opacity(), 0.0);
    assert!(!bar.geometry(size).visible, "transparent paints nothing");
    assert!(!bar.pointer_down(size, Offset::new(116., 12.)));

    // A mouse hovering the padded track brings it into view.
    bar.pointer_hover(size, Offset::new(116., 12.), PointerDeviceKind::Mouse);
    bar.tick(t0 + ms(10));
    bar.tick(t0 + ms(310));
    assert_eq!(bar.opacity(), 1.0);
    // Leaving restarts timeToFade.
    bar.pointer_exit();
    bar.tick(t0 + ms(400));
    bar.tick(t0 + ms(999));
    assert_eq!(bar.opacity(), 1.0);
    bar.tick(t0 + ms(1_300));
    assert_eq!(bar.opacity(), 0.0);

    // Scrolling reveals it again and holds it for timeToFade.
    controller.jump_to(40.);
    bar.tick(t0 + ms(2_000));
    bar.tick(t0 + ms(2_300));
    assert_eq!(bar.opacity(), 1.0);
    bar.tick(t0 + ms(2_599));
    assert_eq!(bar.opacity(), 1.0);
    bar.tick(t0 + ms(2_900));
    assert_eq!(bar.opacity(), 0.0);
}

#[test]
fn raw_scrollbar_fade_uses_its_fade_duration_and_time_to_fade() {
    use incular_widgets::PointerDeviceKind;
    assert_eq!(
        RawScrollbarStyle::default().fade_duration,
        std::time::Duration::from_millis(300)
    );
    assert_eq!(
        RawScrollbarStyle::default().time_to_fade,
        std::time::Duration::from_millis(600)
    );
    let controller = ScrollController::new();
    controller
        .try_set_metrics_context(Axis::Vertical, false)
        .expect("free controller declares context");
    controller
        .update_extents(500., 100.)
        .expect("free controller publishes");
    let size = Size::new(120., 100.);
    let mut bar = RawScrollbar::new(controller.clone());
    bar.set_style(RawScrollbarStyle {
        fade_duration: ms(100),
        time_to_fade: ms(200),
        ..RawScrollbarStyle::default()
    });
    let t0 = Instant::now();
    bar.tick(t0);
    bar.pointer_hover(size, Offset::new(116., 12.), PointerDeviceKind::Mouse);
    bar.tick(t0 + ms(10));
    // Fades in over the 100 ms fade duration.
    bar.tick(t0 + ms(110));
    assert_eq!(bar.opacity(), 1.0);
    // Leaving starts the 200 ms timer, then a 100 ms fade out.
    bar.pointer_exit();
    bar.tick(t0 + ms(120));
    bar.tick(t0 + ms(319));
    assert_eq!(bar.opacity(), 1.0);
    bar.tick(t0 + ms(420));
    assert_eq!(bar.opacity(), 0.0);
}

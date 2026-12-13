//! Geometry contract for retained transforms: one shared resolution
//! across paint, hit testing, and semantics.
//!
//! Every case mounts, lays out, and paints first, then updates and
//! re-runs the phases: painted geometry comes from `content_transform`,
//! hits must land inside the new location and miss the old one, semantic
//! bounds must follow, element/render identity must hold, and phase
//! counters must show the documented invalidation (presentation
//! transforms are compositor-only; `RotatedBox` is layout-neutral by
//! construction and rotates at the compositor like every `Transform`).
//! Asymmetric 40x20 fixtures keep incorrect origins and axis swaps
//! observable. Singular and non-finite transforms are documented policy:
//! `inverse_transform_point` returns `None`, so hits miss while paint
//! and semantics keep their cached values.

mod common;

use common::*;
use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform as CoreTransform};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::internal::*;
use incular_widgets::{FractionalTranslation, RotatedBox, Transform, Widget};
use std::time::Instant;

const CHILD: (f32, f32) = (40., 20.);

fn child_box() -> Widget {
    Widget::box_(Size::new(CHILD.0, CHILD.1), Color::WHITE)
}

fn button() -> Widget {
    action(Size::new(CHILD.0, CHILD.1), Color::WHITE, ActionId(1))
        .accessibility_label("moved child")
}

/// The 40x20 button at the top-left of a larger node.
fn placed() -> Widget {
    incular_widgets::Align::new(incular_config::Alignment::TOP_LEFT, button()).into()
}

fn layout_paint_loose(tree: &mut WidgetTree) {
    let constraints = Constraints::loose(Size::new(200., 200.));
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
}

fn approx_eq(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.1,
        "{what}: expected {expected}, got {actual}"
    );
}

#[test]
fn translation_update_is_compositor_only() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(Transform::scale(1., button()).into()).unwrap();
    let moved = tree.children(root).unwrap()[0];
    layout_paint_loose(&mut tree);
    let before_paint = tree.paint();
    let before = tree.diagnostics();
    tree.update(
        root,
        Transform::translation(Offset::new(20., 10.), button()).into(),
    )
    .expect("update");
    layout_paint_loose(&mut tree);
    assert_eq!(tree.children(root).unwrap()[0], moved);
    let after = tree.diagnostics();
    assert_eq!(
        after.layouts, before.layouts,
        "translation must not relayout"
    );
    assert_eq!(after.paints, before.paints, "translation must not repaint");
    assert_eq!(
        after.compositor_only_updates - before.compositor_only_updates,
        1
    );
    // The cached child picture is reused verbatim; only the cheap
    // wrapping translation command reflects the new offset.
    fn child_commands(list: &DisplayList) -> Vec<PaintCommand> {
        list.expanded()
            .commands()
            .iter()
            .filter(|command| {
                !matches!(
                    command,
                    PaintCommand::PushTransform { .. } | PaintCommand::PopTransform
                )
            })
            .cloned()
            .collect()
    }
    assert_eq!(child_commands(&tree.paint()), child_commands(&before_paint));
    let hit = tree
        .hit_test(Offset::new(25., 15.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    assert!(tree.hit_test(Offset::new(5., 5.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("moved semantics");
    assert_eq!(semantic.bounds.origin, Offset::new(20., 10.));
    assert_eq!(semantic.bounds.size, Size::new(CHILD.0, CHILD.1));
}

#[test]
fn scale_about_default_center_moves_geometry() {
    // Loose constraints keep the node exactly the child size, so both
    // size bases agree here; the tight-constraints basis split has its
    // own regression below.
    let mut tree = WidgetTree::new();
    let root = tree.mount(Transform::scale(1., button()).into()).unwrap();
    let moved = tree.children(root).unwrap()[0];
    layout_paint_loose(&mut tree);
    tree.update(root, Transform::scale(2., button()).into())
        .expect("update");
    layout_paint_loose(&mut tree);
    assert_eq!(tree.children(root).unwrap()[0], moved);
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("scale transform");
    let bounds = transform.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(bounds.origin.x, -20., "scale bbox x");
    approx_eq(bounds.origin.y, -10., "scale bbox y");
    approx_eq(bounds.size.width, 80., "scale bbox width");
    approx_eq(bounds.size.height, 40., "scale bbox height");
    let hit = tree
        .hit_test(Offset::new(0., 0.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    assert!(tree.hit_test(Offset::new(70., 25.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("scaled semantics");
    approx_eq(semantic.bounds.origin.x, -20., "semantic x");
    approx_eq(semantic.bounds.size.width, 80., "semantic width");
}

#[test]
fn rotation_quarter_turn_about_default_center() {
    use std::f32::consts::FRAC_PI_2;
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Transform::new(CoreTransform::IDENTITY, button()).into())
        .unwrap();
    let moved = tree.children(root).unwrap()[0];
    layout_paint_loose(&mut tree);
    let before = tree.diagnostics();
    tree.update(root, Transform::rotation(FRAC_PI_2, button()).into())
        .expect("update");
    layout_paint_loose(&mut tree);
    assert_eq!(tree.children(root).unwrap()[0], moved);
    let after = tree.diagnostics();
    assert_eq!(after.layouts, before.layouts, "rotation must not relayout");
    assert_eq!(after.paints, before.paints, "rotation must not repaint");
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("rotation transform");
    let bounds = transform.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(bounds.size.width, 20., "rotated width");
    approx_eq(bounds.size.height, 40., "rotated height");
    approx_eq(bounds.origin.x, 10., "rotated x");
    approx_eq(bounds.origin.y, -10., "rotated y");
    // Inside the rotated (20x40) location hits; the vacated corner misses.
    let hit = tree
        .hit_test(Offset::new(20., 10.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    assert!(tree.hit_test(Offset::new(35., 5.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("rotated semantics");
    approx_eq(semantic.bounds.size.width, 20., "semantic width");
    approx_eq(semantic.bounds.size.height, 40., "semantic height");
}

#[test]
fn nonzero_origin_changes_the_pivot() {
    use std::f32::consts::FRAC_PI_2;
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Transform::rotation(FRAC_PI_2, child_box()).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let centered = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("centered transform");
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Transform::new(CoreTransform::rotation(FRAC_PI_2), child_box())
                .origin(Offset::ZERO)
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let corner = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("corner transform");
    let centered_box = centered.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    let corner_box = corner.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(centered_box.size.width, 20., "centered width");
    approx_eq(corner_box.size.width, 20., "corner width");
    approx_eq(corner_box.origin.x, -20., "corner pivot x");
    approx_eq(corner_box.origin.y, 0., "corner pivot y");
    assert!(
        (centered_box.origin.x - corner_box.origin.x).abs() > 1.
            || (centered_box.origin.y - corner_box.origin.y).abs() > 1.,
        "origin must move the pivot: centered {centered_box:?}, corner {corner_box:?}"
    );
}

#[test]
fn tight_constraints_pivot_on_the_node_size() {
    use std::f32::consts::FRAC_PI_2;
    // Fixture: tight 100x80 constraints size the transform node, which
    // holds a 40x20 child at its top-left (a proxy hands tight constraints
    // to its child, so an `Align` keeps the child at its own size). The
    // pivot is the node's center (50, 40). Expected coordinates below are
    // derived by hand from that contract: scale 2 about (50, 40) maps the
    // child origin (0,0) to (50,40)+2*(-50,-40) = (-50,-40), and a quarter
    // turn about (50, 40) maps (0,20) to (50,40)+R(-50,-20) = (70,-10)
    // with R(x,y) = (-y,x) as pinned by the rotation tests.
    let constraints = Constraints::tight(Size::new(100., 80.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(Transform::scale(1., placed()).into()).unwrap();
    let placed_element = tree.children(root).unwrap()[0];
    let scaled = tree.children(placed_element).unwrap()[0];
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
    assert_eq!(
        tree.render_size(tree.render_id(root).unwrap()),
        Some(Size::new(100., 80.))
    );
    let before = tree.diagnostics();
    tree.update(root, Transform::scale(2., placed()).into())
        .expect("update");
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
    assert_eq!(tree.children(root).unwrap()[0], placed_element);
    let after = tree.diagnostics();
    assert_eq!(after.layouts, before.layouts, "scale must not relayout");
    assert_eq!(after.paints, before.paints, "scale must not repaint");
    assert_eq!(
        after.compositor_only_updates - before.compositor_only_updates,
        1
    );
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("scale transform");
    let bounds = transform.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(bounds.origin.x, -50., "node-basis pivot x");
    approx_eq(bounds.origin.y, -40., "node-basis pivot y");
    approx_eq(bounds.size.width, 80., "scaled width");
    approx_eq(bounds.size.height, 40., "scaled height");
    // Scale 0.5 keeps geometry on screen: node basis gives (25,20)-(45,30)
    // while a child basis would give (10,5)-(30,15); hits distinguish.
    tree.update(root, Transform::scale(0.5, placed()).into())
        .expect("update");
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
    assert_eq!(tree.children(root).unwrap()[0], placed_element);
    let hit = tree
        .hit_test(Offset::new(40., 25.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(scaled));
    assert!(tree.hit_test(Offset::new(15., 10.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(scaled)
        .and_then(|id| tree.semantics().node(id))
        .expect("scaled semantics");
    approx_eq(semantic.bounds.origin.x, 25., "semantic x");
    approx_eq(semantic.bounds.origin.y, 20., "semantic y");
    approx_eq(semantic.bounds.size.width, 20., "semantic width");
    approx_eq(semantic.bounds.size.height, 10., "semantic height");

    // Rotation about the default origin agrees on the node basis:
    // (0,0) -> (90,-10), so the 40x20 bbox starts at (70,-30).
    tree.update(root, Transform::rotation(FRAC_PI_2, placed()).into())
        .expect("update");
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
    assert_eq!(tree.children(root).unwrap()[0], placed_element);
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("rotation transform");
    let bounds = transform.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(bounds.origin.x, 70., "rotated node-basis x");
    approx_eq(bounds.origin.y, -10., "rotated node-basis y");
    approx_eq(bounds.size.width, 20., "rotated width");
    approx_eq(bounds.size.height, 40., "rotated height");
    let hit = tree
        .hit_test(Offset::new(80., 0.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(scaled));
    assert!(tree.hit_test(Offset::new(40., 25.)).is_none());

    // Explicit-origin control is basis-independent: rotation about (0,0)
    // maps (40,0) -> (0,-40) and (0,20) -> (-20,0) on either basis.
    tree.update(
        root,
        Transform::new(CoreTransform::rotation(FRAC_PI_2), placed())
            .origin(Offset::ZERO)
            .into(),
    )
    .expect("update");
    tree.layout(constraints).expect("layout");
    let _ = tree.paint();
    assert_eq!(tree.children(root).unwrap()[0], placed_element);
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("corner transform");
    let bounds = transform.transform_rect_bbox(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(CHILD.0, CHILD.1),
    ));
    approx_eq(bounds.origin.x, -20., "corner pivot x");
    approx_eq(bounds.origin.y, 0., "corner pivot y");
}

#[test]
fn fractional_translation_scales_by_child_size() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(FractionalTranslation::new(Offset::new(0.5, 0.5), button()).into())
        .unwrap();
    let moved = tree.children(root).unwrap()[0];
    layout_paint_loose(&mut tree);
    let transform = tree
        .content_transform(tree.render_id(root).unwrap())
        .expect("fraction transform");
    assert_eq!(transform.translation_offset(), Offset::new(20., 10.));
    // Painted at x 20..60, y 10..30 but laid out at 0..40, 0..20:
    // hits follow paint.
    let hit = tree
        .hit_test(Offset::new(50., 15.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    assert!(tree.hit_test(Offset::new(5., 5.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("fraction semantics");
    assert_eq!(semantic.bounds.origin, Offset::new(20., 10.));
    assert_eq!(semantic.bounds.size, Size::new(CHILD.0, CHILD.1));
}

#[test]
fn fractional_translation_hit_tests_flag_selects_coordinate_space() {
    for converts in [true, false] {
        let mut tree = WidgetTree::new();
        let widget = FractionalTranslation::new(Offset::new(0.5, 0.), button())
            .transform_hit_tests(converts);
        let root = tree.mount(widget.into()).unwrap();
        let moved = tree.children(root).unwrap()[0];
        layout_paint_loose(&mut tree);
        tree.update_compositor(Instant::now()).expect("compositor");
        let painted_only = tree
            .hit_test(Offset::new(50., 5.))
            .and_then(|render| tree.element_for_render(render));
        let layout_only = tree
            .hit_test(Offset::new(5., 5.))
            .and_then(|render| tree.element_for_render(render));
        if converts {
            assert_eq!(painted_only, Some(moved));
            assert_eq!(layout_only, None);
        } else {
            // Hits land in layout space: the button answers at its laid
            // out position, while the painted-only point never reaches it
            // through the transform.
            assert_eq!(layout_only, Some(moved));
            assert_ne!(painted_only, Some(moved));
        }
        // Painting and semantics always follow the visual transform.
        tree.update_semantics();
        let semantic = tree
            .semantic_node_for_element(moved)
            .and_then(|id| tree.semantics().node(id))
            .expect("flag semantics");
        assert_eq!(semantic.bounds.origin, Offset::new(20., 0.));
    }
}

#[test]
fn rotated_box_swaps_layout_size_and_rotates_geometry() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(RotatedBox::new(1, button()).into()).unwrap();
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    // Flutter 3.41.7 `RenderRotatedBox.performLayout`
    // (rendering/rotated_box.dart:88-99) rotates before layout: an odd turn
    // lays the child out with flipped constraints and reports the swapped
    // size, so the 40x20 child yields a 20x40 box.
    assert_eq!(
        tree.render_size(tree.render_id(root).unwrap()),
        Some(Size::new(CHILD.1, CHILD.0))
    );
    // The paint transform (translate(size/2) * rotate * translate(-child/2))
    // maps the rotated child exactly onto the box, so its world bounds are
    // the box itself.
    let mut leaf = root;
    while let Some([only]) = tree.children(leaf) {
        leaf = *only;
    }
    let world = tree.element_bounds(leaf).expect("child bounds");
    approx_eq(world.origin.x, 0., "rotated x");
    approx_eq(world.origin.y, 0., "rotated y");
    approx_eq(world.size.width, 20., "rotated width");
    approx_eq(world.size.height, 40., "rotated height");
    // Hit testing goes through the same paint transform
    // (rotated_box.dart:102-114).
    let hit = tree
        .hit_test(Offset::new(10., 30.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(leaf));
    assert!(tree.hit_test(Offset::new(35., 5.)).is_none());
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(leaf)
        .and_then(|id| tree.semantics().node(id))
        .expect("rotated semantics");
    approx_eq(semantic.bounds.size.width, 20., "semantic width");
    approx_eq(semantic.bounds.size.height, 40., "semantic height");
}

#[test]
fn reapplying_identical_transform_schedules_no_phases() {
    let make = || {
        Transform::translation(
            Offset::new(20., 10.),
            Widget::box_(Size::new(20., 20.), Color::WHITE),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make()).unwrap();
    layout_paint_loose(&mut tree);
    let before = tree.diagnostics();
    tree.update(root, make()).expect("update");
    layout_paint_loose(&mut tree);
    let after = tree.diagnostics();
    assert_eq!(after.layouts, before.layouts);
    assert_eq!(after.paints, before.paints);
    assert_eq!(after.composites, before.composites);
    assert!(after.identical_child_bailouts > before.identical_child_bailouts);
}

#[test]
fn fractional_translation_builder_matches_fluent_construction() {
    let child = Widget::box_(Size::new(10., 10.), Color::WHITE);
    assert_eq!(
        FractionalTranslation::builder()
            .translation(Offset::new(0.5, 0.25))
            .transform_hit_tests(false)
            .child(child.clone())
            .build(),
        FractionalTranslation::new(Offset::new(0.5, 0.25), child).transform_hit_tests(false)
    );
}

#[test]
fn rotated_box_builder_matches_fluent_construction() {
    let child = Widget::box_(Size::new(10., 10.), Color::WHITE);
    assert_eq!(
        RotatedBox::builder()
            .quarter_turns(3)
            .child(child.clone())
            .build(),
        RotatedBox::new(3, child)
    );
}

#[test]
fn quarter_turn_paint_matrices_are_exact_at_the_reference_viewport_size() {
    use incular_widgets::RepaintBoundary;
    use std::f32::consts::{FRAC_PI_2, PI};

    let boundary = || RepaintBoundary::new(Widget::box_(Size::new(800., 600.), Color::WHITE));
    let rotate = |angle| Widget::from(Transform::rotation(angle, boundary()));
    let mut tree = WidgetTree::new();
    let root = tree.mount(rotate(FRAC_PI_2)).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let repaint = |tree: &mut WidgetTree| {
        tree.layout(constraints).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.paint()
    };
    let painted_transform = |list: &DisplayList| {
        let mut stack = vec![CoreTransform::IDENTITY];
        let mut actual = Vec::new();
        for op in list.expanded().commands() {
            let current = *stack.last().unwrap();
            match op {
                PaintCommand::PushTransform { transform } => stack.push(current.then(*transform)),
                PaintCommand::PopTransform => {
                    stack.pop();
                }
                PaintCommand::Rect {
                    color: Color::WHITE,
                    ..
                } => actual.push(current),
                _ => {}
            }
        }
        assert_eq!(stack.len(), 1);
        actual
    };
    for (angle, expected) in [
        (FRAC_PI_2, [0., 1., -1., 0., 700., -100.]),
        (PI, [-1., 0., 0., -1., 800., 600.]),
        (3. * FRAC_PI_2, [0., -1., 1., 0., 100., 700.]),
        (-FRAC_PI_2, [0., -1., 1., 0., 100., 700.]),
        (0., [1., 0., 0., 1., 0., 0.]),
    ] {
        tree.update(root, rotate(angle)).unwrap();
        let list = repaint(&mut tree);
        let transform = CoreTransform::from_coefficients(expected);
        assert_eq!(
            tree.content_transform(tree.render_id(root).unwrap()),
            Some(transform)
        );
        assert_eq!(painted_transform(&list), [transform]);
    }
    let identity = repaint(&mut tree);
    let mut plain = WidgetTree::new();
    plain.mount(boundary().into()).unwrap();
    let untransformed = repaint(&mut plain);
    assert_eq!(
        painted_transform(&identity),
        painted_transform(&untransformed)
    );

    tree.update(root, rotate(FRAC_PI_2 + 0.0001)).unwrap();
    let _ = repaint(&mut tree);
    let off_axis = tree
        .content_transform(tree.render_id(root).unwrap())
        .unwrap();
    assert_ne!(off_axis.to_kurbo().as_coeffs()[0], 0.);
}
#[test]
fn a_scale_inside_padding_does_not_scale_its_outer_layout_offset() {
    use incular_config::EdgeInsets;
    use incular_widgets::{GlobalKey, Padding, Placeholder};

    let key = GlobalKey::new();
    let placeholder = Widget::from(Placeholder::new()).with_key(key);
    let tree_widget = Padding::new(
        EdgeInsets::only(30., 20., 50., 70.),
        Transform::new(CoreTransform::scale(2.), placeholder),
    );
    let mut tree = WidgetTree::new();
    tree.mount(tree_widget.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let target = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(
        tree.element_bounds(target).unwrap().origin,
        Offset::new(30., 20.)
    );

    let list = tree.paint();
    let mut stack = vec![CoreTransform::IDENTITY];
    let mut found = 0;
    for command in list.expanded().commands() {
        let world = *stack.last().unwrap();
        match command {
            PaintCommand::PushTransform { transform } => stack.push(world.then(*transform)),
            PaintCommand::PopTransform => {
                stack.pop();
            }
            PaintCommand::StrokePath { path, .. } => {
                let local = path.tight_bounds().unwrap();
                let world = world.transform_rect_bbox(local);
                assert_eq!(world.origin, Offset::new(30., 20.));
                assert_eq!(world.size, Size::new(1440., 1020.));
                found += 1;
            }
            _ => {}
        }
    }
    assert_eq!(found, 1);
}

#[test]
fn mirrored_quadrants_route_taps_to_the_same_red_child() {
    use incular_config::{Alignment, TextDirection};
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_widgets::{Align, Column, Directionality, GestureDetector, MainAxisSize, Row};
    use std::{cell::Cell, rc::Rc, time::Duration};

    let square = |color| Widget::box_(Size::new(40., 40.), color);
    let taps = Rc::new(Cell::new(0));
    let red = GestureDetector::new(square(Color::rgba(255, 0, 0, 255))).on_tap({
        let taps = Rc::clone(&taps);
        move || taps.set(taps.get() + 1)
    });
    let grid = Widget::from(
        Column::new([
            Row::new([Widget::from(red), square(Color::rgba(0, 255, 0, 255))])
                .main_axis_size(MainAxisSize::Min),
            Row::new([
                square(Color::rgba(0, 0, 255, 255)),
                square(Color::rgba(238, 255, 0, 255)),
            ])
            .main_axis_size(MainAxisSize::Min),
        ])
        .main_axis_size(MainAxisSize::Min),
    );
    let scene = |flip_x, flip_y| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Align::new(
                Alignment::TOP_LEFT,
                Transform::flip(flip_x, flip_y, grid.clone()),
            ),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, false)).unwrap();
    let now = Instant::now();

    for (index, (flip_x, flip_y, red_quadrant)) in [
        (true, false, Offset::new(60., 20.)),
        (false, true, Offset::new(20., 60.)),
        (true, true, Offset::new(60., 60.)),
        (false, false, Offset::new(20., 20.)),
    ]
    .into_iter()
    .enumerate()
    {
        tree.update(root, scene(flip_x, flip_y)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let _ = tree.paint();
        let before = taps.get();
        for (tap, position) in [
            Offset::new(20., 20.),
            Offset::new(60., 20.),
            Offset::new(20., 60.),
            Offset::new(60., 60.),
        ]
        .into_iter()
        .enumerate()
        {
            let expected = taps.get() + u32::from(position == red_quadrant);
            let pointer = 1 + 4 * index as u64 + tap as u64;
            for (phase, elapsed) in [(PointerPhase::Down, 0), (PointerPhase::Up, 10)] {
                let _ = tree.dispatch_pointer_gesture_in_window(
                    0,
                    1,
                    PointerDeviceKind::Touch,
                    PointerEvent {
                        phase,
                        pointer,
                        position,
                        time: now + Duration::from_millis(pointer * 20 + elapsed),
                    },
                );
            }
            assert_eq!(
                taps.get(),
                expected,
                "flip x={flip_x}, y={flip_y}, point={position:?}"
            );
        }
        assert_eq!(taps.get(), before + 1);
    }
}

#[test]
fn zero_area_flip_of_a_placeholder_stays_zero_sized_and_paints_safely() {
    use incular_config::TextDirection;
    use incular_widgets::{Center, Directionality, GlobalKey, Placeholder};

    let key = GlobalKey::new();
    let flipped = Widget::from(Transform::flip(false, true, Placeholder::new())).with_key(key);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(flipped)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    let target = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(tree.element_bounds(target).unwrap().size, Size::ZERO);
    let _ = tree.try_paint().unwrap();
}

#[test]
fn nested_translations_deliver_pointer_down_outside_the_first_child_layout_box() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::RawPointerEvent;
    use incular_widgets::{GlobalKey, Listener};
    use std::{cell::RefCell, rc::Rc};

    let key = GlobalKey::new();
    let received = Rc::new(RefCell::new(Vec::new()));
    let listener = Listener::new(Widget::box_(Size::new(800., 600.), Color::BLACK).with_key(key))
        .on_pointer_down({
            let received = Rc::clone(&received);
            move |event| {
                received
                    .borrow_mut()
                    .push((event.position, event.local_position))
            }
        });
    let translated = Transform::translation(
        Offset::new(100., 50.),
        Transform::translation(Offset::new(1000., 1000.), listener),
    );
    let mut tree = WidgetTree::new();
    tree.mount(translated.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let target = tree.element_with_key(&key.into()).unwrap();
    let bounds = tree.element_bounds(target).unwrap();
    let hit = bounds.origin + Offset::new(bounds.size.width * 0.5, bounds.size.height * 0.5);
    assert_eq!(hit, Offset::new(1500., 1350.));
    let down = |pointer, position| {
        RawPointerEvent::new(
            pointer,
            1,
            PointerDeviceKind::Touch,
            1,
            position,
            PointerPhase::Down,
            Instant::now(),
        )
    };
    let _ = tree.dispatch_raw_pointer(down(1, Offset::new(400., 300.)));
    assert!(received.borrow().is_empty());
    let _ = tree.dispatch_raw_pointer(down(2, hit));
    assert_eq!(&*received.borrow(), &[(hit, Offset::new(400., 300.))]);
    assert!(tree.hit_test(hit).is_some());
}

#[test]
fn a_zero_depth_matrix_culls_paint_without_culling_planar_pointer_hits() {
    use incular_core::{Matrix4, PointerDeviceKind, PointerPhase};
    use incular_widgets::{HitTestBehavior, Listener, RawPointerEvent, Stack};

    for perspective in [false, true] {
        let (contact, local) = if perspective {
            (Offset::new(18., 20.), Offset::new(16., 10.))
        } else {
            (Offset::new(13., 20.), Offset::new(3., 5.))
        };
        let received = Rc::new(RefCell::new(Vec::new()));
        let scene = |depth| {
            let mut entries = *Matrix4::IDENTITY.columns();
            entries[10] = depth;
            entries[3] = if perspective { 1. / 16. } else { 0. };
            let target = Widget::from(
                Listener::new(Widget::box_(Size::new(20., 30.), Color::WHITE))
                    .behavior(HitTestBehavior::Opaque)
                    .on_pointer_down({
                        let received = Rc::clone(&received);
                        move |event| received.borrow_mut().push(event.local_position)
                    }),
            )
            .with_key("target");
            let transform = Transform::from_matrix4(Matrix4::from_columns(entries), target)
                .unwrap()
                .origin(Offset::ZERO);
            Widget::from(Stack::new([Positioned::new(transform).left(10.).top(15.)]))
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(0.)).unwrap();
        let bounds = Constraints::tight(Size::new(80., 80.));
        let mut original = None;
        for (index, depth) in [0., 1., 0., 1.].into_iter().enumerate() {
            tree.update(root, scene(depth)).unwrap();
            tree.layout(bounds).unwrap();
            let paint = tree.paint();
            let target = tree.element_with_key(&"target".into()).unwrap();
            let render = tree.render_id(target).unwrap();
            assert_eq!(render, *original.get_or_insert(render));
            assert_eq!(tree.render_size(render), Some(Size::new(20., 30.)));
            for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
                tree.dispatch_raw_pointer(RawPointerEvent::new(
                    (index + 1) as _,
                    1,
                    PointerDeviceKind::Touch,
                    buttons,
                    contact,
                    phase,
                    Instant::now(),
                ));
            }
            assert_eq!(
                received.take(),
                [local],
                "perspective={perspective}, depth={depth}"
            );
            assert_eq!(
                rect_origins(&paint).is_empty(),
                depth == 0.,
                "perspective={perspective}, depth={depth}"
            );
        }
    }
}

#[test]
fn planar_pointer_hits_accept_either_nonzero_projective_divisor() {
    use incular_core::{Matrix4, PointerDeviceKind, PointerPhase};
    use incular_widgets::{HitTestBehavior, Listener, RawPointerEvent, Stack};

    let hits = Rc::new(RefCell::new(Vec::new()));
    let scene = |sign| {
        let mut matrix = *Matrix4::IDENTITY.columns();
        matrix[0] = sign;
        matrix[3] = sign / 16.;
        matrix[5] = sign;
        matrix[15] = sign;
        let target = Widget::from(
            Listener::new(Widget::box_(Size::new(20., 30.), Color::WHITE))
                .behavior(HitTestBehavior::Opaque)
                .on_pointer_down({
                    let hits = Rc::clone(&hits);
                    move |event| hits.borrow_mut().push(event.local_position)
                }),
        )
        .with_key("target");
        let transform = Transform::from_matrix4(Matrix4::from_columns(matrix), target).unwrap();
        Widget::from(Stack::new([Positioned::new(transform).left(10.).top(15.)]))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1.)).unwrap();
    let mut retained = None;
    let mut pointer = 0;
    let contact = Offset::new(18., 20.);
    let local = Offset::new(16., 10.);
    for sign in [1., -1., 1.] {
        tree.update(root, scene(sign)).unwrap();
        tree.layout(Constraints::tight(Size::new(80., 80.)))
            .unwrap();
        let paint = tree.paint();
        let target = tree.element_with_key(&"target".into()).unwrap();
        assert_eq!(target, *retained.get_or_insert(target));
        assert_eq!(
            tree.element_local_to_global(target, local, None).unwrap(),
            contact
        );
        assert_eq!(rect_origins(&paint).is_empty(), sign < 0.);
        for (point, expected) in [
            (Offset::new(26., 20.), [].as_slice()),
            (contact, [local].as_slice()),
        ] {
            pointer += 1;
            for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
                tree.dispatch_raw_pointer(RawPointerEvent::new(
                    pointer,
                    1,
                    PointerDeviceKind::Touch,
                    buttons,
                    point,
                    phase,
                    Instant::now(),
                ));
            }
            assert_eq!(hits.take(), expected, "divisor sign {sign} at {point:?}");
        }
    }
}

#[test]
fn an_opted_out_outer_transform_does_not_bound_a_nested_hit() {
    let scene = || {
        Transform::translation(
            Offset::new(50., 50.),
            Transform::translation(Offset::new(1000., 1000.), button()),
        )
        .transform_hit_tests(false)
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene().into()).unwrap();
    layout_paint_loose(&mut tree);
    assert!(tree.hit_test(Offset::new(1020., 1010.)).is_some());
    assert!(tree.hit_test(Offset::new(1070., 1060.)).is_none());

    let mut clipped = WidgetTree::new();
    clipped
        .mount(incular_widgets::ClipRect::new(scene()).into())
        .unwrap();
    layout_paint_loose(&mut clipped);
    assert!(clipped.hit_test(Offset::new(1020., 1010.)).is_none());
}
#[test]
fn uniform_and_independent_scale_factors_share_the_child_center_pivot() {
    use incular_config::TextDirection;
    use incular_widgets::{Center, Directionality, GlobalKey, SizedBox};

    for (uniform, expected_size) in [
        (true, Size::new(225., 150.)),
        (false, Size::new(225., 120.)),
    ] {
        let key = GlobalKey::new();
        let child = Widget::box_(Size::new(150., 100.), Color::WHITE).with_key(key);
        let scale = if uniform {
            Transform::scale(1.5, child)
        } else {
            Transform::scale_non_uniform(1.5, 1.2, child)
        };
        let mut tree = WidgetTree::new();
        tree.mount(
            Directionality::new(
                TextDirection::Ltr,
                SizedBox::square(400.).child(Center::new(scale)),
            )
            .into(),
        )
        .unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let child_element = tree.element_with_key(&key.into()).unwrap();
        let child_render = tree.render_id(child_element).unwrap();
        assert_eq!(tree.render_size(child_render), Some(Size::new(150., 100.)));

        let bounds = tree.element_bounds(child_element).unwrap();
        approx_eq(bounds.size.width, expected_size.width, "visual width");
        approx_eq(bounds.size.height, expected_size.height, "visual height");
        approx_eq(
            bounds.origin.x + bounds.size.width / 2.,
            400.,
            "paint center X",
        );
        approx_eq(
            bounds.origin.y + bounds.size.height / 2.,
            300.,
            "paint center Y",
        );
    }
}

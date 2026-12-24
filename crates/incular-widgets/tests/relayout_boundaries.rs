//! Relayout boundaries under tight constraints and under loose constraints
//! where the parent does not use child size. Compare incremental layouts
//! with freshly mounted trees and check actual dependent geometry.

use incular_config::{Alignment, Constraints, CrossAxisAlignment, EdgeInsets};
use incular_core::{Rect, Size};
use incular_text::TextStyle;
use incular_widgets::internal::{ElementId, WidgetTree};
use incular_widgets::{
    Align, Center, Column, Directionality, IntrinsicWidth, Padding, Positioned, Row, SizedBox,
    Stack, Text, TextDirection, Widget, Wrap,
};

fn bounds() -> Constraints {
    Constraints::tight(Size::new(400., 300.))
}

fn text(label: &str, size: f32) -> Widget {
    Text::new(label)
        .style(TextStyle {
            size,
            ..Default::default()
        })
        .into()
}

fn ltr(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

/// Every element's global bounds, in tree order.
fn geometry(tree: &WidgetTree) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut stack: Vec<ElementId> = tree.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        out.push(tree.element_bounds(id).expect("bounds"));
        stack.extend(tree.children(id).expect("children").iter().rev());
    }
    out
}

fn fresh(widget: Widget) -> Vec<Rect> {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(bounds()).expect("layout");
    geometry(&tree)
}

/// Mounts `first`, updates the root to `second`, and returns the number of
/// render objects the update laid out.
fn update(first: Widget, second: &Widget) -> (WidgetTree, u64) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(first).expect("mount");
    tree.layout(bounds()).expect("layout");
    let before = tree.diagnostics().layouts;
    tree.update(root, second.clone()).expect("update");
    tree.layout(bounds()).expect("relayout");
    let laid_out = tree.diagnostics().layouts - before;
    (tree, laid_out)
}

fn rows(label: &str) -> Widget {
    ltr(Column::new((0..20).map(|row| {
        let label = if row == 10 { label } else { "row" };
        SizedBox::from_dimensions(Some(200.), Some(20.), Some(text(label, 14.)))
    })))
}

#[test]
fn a_change_under_a_tight_box_lays_out_only_that_box() {
    let next = rows("a much longer label");
    let (tree, laid_out) = update(rows("short"), &next);
    assert_eq!(geometry(&tree), fresh(next));
    assert_eq!(laid_out, 1, "only the text below the fixed-size row");
}

fn intrinsic(label: &str) -> Widget {
    // IntrinsicWidth reads its child's intrinsic width, then gives it tight
    // width; the SizedBox adds a tight height, so the text is tight too.
    ltr(Center::new(IntrinsicWidth::new(SizedBox::from_dimensions(
        None,
        Some(20.),
        Some(text(label, 14.)),
    ))))
}

#[test]
fn a_tight_node_whose_ancestor_was_measured_reports_to_that_ancestor() {
    let next = intrinsic("a much longer label");
    let (tree, _) = update(intrinsic("short"), &next);
    let fresh = fresh(next);
    assert_eq!(geometry(&tree), fresh);
    assert!(
        fresh[2].size.width > 100.,
        "IntrinsicWidth grew with its text"
    );
}

fn baseline_row(size: f32) -> Widget {
    ltr(Row::new([
        SizedBox::from_dimensions(Some(120.), Some(60.), Some(text("Ag", size))).into(),
        text("Ag", 14.),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Baseline))
}

#[test]
fn a_boundary_whose_baseline_moves_lays_out_its_parent() {
    let next = baseline_row(40.);
    let (tree, _) = update(baseline_row(12.), &next);
    assert_eq!(geometry(&tree), fresh(next));
}

fn icon_rows(label: &str, size: f32) -> Widget {
    ltr(Column::new((0..20).map(|row| {
        let label = if row == 10 { label } else { "row" };
        // An icon-sized box and a label, baseline-aligned, in a fixed row.
        let content = Row::new([
            SizedBox::from_dimensions(Some(16.), Some(16.), None::<Widget>).into(),
            text(label, if row == 10 { size } else { 14. }),
            text("Ag", 14.),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Baseline);
        SizedBox::from_dimensions(Some(200.), Some(20.), Some(content))
    })))
}

#[test]
fn a_change_in_a_row_under_a_tight_box_lays_out_only_that_box() {
    let next = icon_rows("a much longer label", 14.);
    let (tree, laid_out) = update(icon_rows("short", 14.), &next);
    assert_eq!(geometry(&tree), fresh(next));
    assert_eq!(
        laid_out, 2,
        "only the row and the text below the fixed-size box"
    );
}

#[test]
fn a_row_under_a_tight_box_realigns_its_baselines() {
    // The row reads its children's baselines; stopping above it must still
    // lay it out again so the other labels move to the new baseline.
    let next = icon_rows("Ag", 18.);
    let (tree, _) = update(icon_rows("Ag", 12.), &next);
    assert_eq!(geometry(&tree), fresh(next));
}

fn chip_cards(label: &str) -> Widget {
    ltr(Column::new((0..10).map(|card| {
        let label = if card == 5 { label } else { "chip" };
        // Chips that wrap inside a fixed-size card.
        let chips = Wrap::new([text("one", 14.), text(label, 14.), text("three", 14.)]);
        SizedBox::from_dimensions(Some(160.), Some(28.), Some(chips))
    })))
}

#[test]
fn a_change_in_a_wrap_under_a_tight_box_lays_out_only_that_box() {
    let next = chip_cards("a much longer chip");
    let (tree, laid_out) = update(chip_cards("short"), &next);
    assert_eq!(geometry(&tree), fresh(next));
    // The wrap moves its other chips, but no other card is laid out.
    assert!(laid_out <= 4, "{laid_out} render objects laid out");
}

fn stacked_cards(label: &str) -> Widget {
    // Fixed-size cards placed in a stack, as an overlay or a route places
    // its pages.
    ltr(Stack::new((0..6).map(|card| {
        let label = if card == 3 { label } else { "card" };
        Widget::from(
            Positioned::new(Column::new([text(label, 14.), text("body", 12.)]))
                .left(10. + card as f32 * 5.)
                .top(card as f32 * 40.)
                .width(160.)
                .height(36.),
        )
    })))
}

#[test]
fn a_change_in_a_positioned_card_lays_out_only_that_card() {
    let next = stacked_cards("a much longer title");
    let (tree, laid_out) = update(stacked_cards("short"), &next);
    assert_eq!(geometry(&tree), fresh(next));
    assert!(
        laid_out <= 3,
        "{laid_out} render objects laid out: the card's column and its texts"
    );
}

fn moved_card(left: f32) -> Widget {
    ltr(Stack::new([Widget::from(
        Positioned::new(text("card", 14.))
            .left(left)
            .top(10.)
            .width(160.)
            .height(36.),
    )]))
}

#[test]
fn a_moved_tight_positioned_child_is_placed_by_its_stack() {
    // The stack reads `Positioned`'s offsets, so their change reaches it
    // even though the child's size is fixed.
    let next = moved_card(120.);
    let (tree, _) = update(moved_card(10.), &next);
    assert_eq!(geometry(&tree), fresh(next));
}

fn padded_rows(inset: f32) -> Widget {
    ltr(Column::new((0..20).map(|row| {
        let inset = if row == 10 { inset } else { 2. };
        // Horizontal insets move the text without moving its baseline, which
        // the boundary would otherwise report to its parent.
        SizedBox::from_dimensions(
            Some(200.),
            Some(24.),
            Some(Padding::new(
                EdgeInsets::horizontal_insets(inset),
                text("row", 14.),
            )),
        )
    })))
}

#[test]
fn a_padding_change_under_a_tight_box_lays_out_only_that_box() {
    let next = padded_rows(30.);
    let (tree, laid_out) = update(padded_rows(2.), &next);
    assert_eq!(geometry(&tree), fresh(next));
    assert!(
        laid_out <= 2,
        "{laid_out} render objects laid out: the padding and its text"
    );
}

fn aligned_rows(alignment: Alignment) -> Widget {
    ltr(Column::new((0..20).map(|row| {
        let alignment = if row == 10 {
            alignment
        } else {
            Alignment::CENTER_LEFT
        };
        SizedBox::from_dimensions(
            Some(200.),
            Some(24.),
            Some(Align::new(alignment, text("row", 14.))),
        )
    })))
}

#[test]
fn an_alignment_change_under_a_tight_box_lays_out_only_that_box() {
    // A horizontal move keeps the text's baseline.
    let next = aligned_rows(Alignment::CENTER_RIGHT);
    let (tree, laid_out) = update(aligned_rows(Alignment::CENTER_LEFT), &next);
    assert_eq!(geometry(&tree), fresh(next));
    assert!(
        laid_out <= 2,
        "{laid_out} render objects laid out: the align and its text"
    );
}

fn badge_rows(badged: bool) -> Widget {
    ltr(Column::new((0..20).map(|row| {
        let mut children = vec![text("row", 14.)];
        if row == 10 && badged {
            children.push(SizedBox::from_dimensions(Some(12.), Some(12.), None::<Widget>).into());
        }
        SizedBox::from_dimensions(Some(200.), Some(20.), Some(Row::new(children)))
    })))
}

#[test]
fn a_child_added_under_a_tight_box_lays_out_only_that_box() {
    for (first, second) in [(false, true), (true, false)] {
        let next = badge_rows(second);
        let (tree, laid_out) = update(badge_rows(first), &next);
        assert_eq!(geometry(&tree), fresh(next));
        assert!(
            laid_out <= 2,
            "{laid_out} render objects laid out: the row and its new child"
        );
    }
}

fn swatch(width: f32) -> Widget {
    Widget::box_(Size::new(width, 18.), incular_core::Color::BLACK).with_key(9_u64)
}

fn swatch_id(tree: &WidgetTree) -> ElementId {
    tree.element_with_key(&incular_widgets::internal::Key::from(9_u64))
        .unwrap()
}

fn resize(tree: &mut WidgetTree, width: f32) -> (u64, u64) {
    let before = tree.diagnostics();
    tree.update(swatch_id(tree), swatch(width)).unwrap();
    tree.layout(bounds()).unwrap();
    let after = tree.diagnostics();
    (
        after.layouts - before.layouts,
        after.layout_cache_hits - before.layout_cache_hits,
    )
}

#[test]
fn independent_loose_child_skips_the_long_column_but_still_updates_its_hit_bounds() {
    use incular_core::Offset;
    use incular_widgets::SizedOverflowBox;
    let scene = |width| {
        ltr(Column::new((0..1_000).map(|row| {
            let child = if row == 0 {
                swatch(width)
            } else {
                Widget::box_(Size::new(20., 18.), incular_core::Color::WHITE)
            };
            SizedOverflowBox::new(Size::new(100., 20.), child).alignment(Alignment::TOP_LEFT)
        })))
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene(10.)).unwrap();
    tree.layout(bounds()).unwrap();
    let _ = tree.paint();
    let leaf = swatch_id(&tree);
    let point = tree.element_bounds(leaf).unwrap().origin + Offset::new(60., 5.);
    assert_ne!(tree.hit_test(point), tree.render_id(leaf));
    for width in [80., 10., 120.] {
        let (layouts, cached) = resize(&mut tree, width);
        eprintln!("loose fixed row: {layouts} laid out, {cached} cached visits");
        let _ = tree.paint();
        assert_eq!(geometry(&tree), fresh(scene(width)));
        assert_eq!(tree.hit_test(point) == tree.render_id(leaf), width > 60.);
        assert_eq!(layouts, 1);
        assert!(cached < 5, "visited {cached} clean siblings");
    }
}

#[test]
fn flow_uses_changed_sizes_in_paint_without_measuring_its_other_children() {
    use incular_core::{Color, Offset, Transform};
    use incular_widgets::{Flow, FlowDelegate, FlowPaintingContext};
    use std::{cell::Cell, rc::Rc};
    struct Strip(Rc<Cell<usize>>);
    impl FlowDelegate for Strip {
        fn get_constraints_for_child(&self, _: usize, constraints: Constraints) -> Constraints {
            self.0.set(self.0.get() + 1);
            constraints.loosen()
        }
        fn paint_children(&self, context: &mut FlowPaintingContext<'_>) {
            let mut x = 0.;
            for i in 0..context.child_count() {
                context.paint_child(i, Transform::translation(Offset::new(x, 0.)), 1.);
                x += context.get_child_size(i).unwrap().width;
            }
        }
        fn should_repaint(&self, _: &Self) -> bool {
            false
        }
    }
    let calls = Rc::new(Cell::new(0));
    let scene = |width| {
        Widget::from(Flow::new(
            Strip(calls.clone()),
            (0..128).map(|i| {
                if i == 0 {
                    swatch(width)
                } else {
                    Widget::box_(Size::new(2., 18.), Color::WHITE).with_key(10_u64 + i)
                }
            }),
        ))
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene(10.)).unwrap();
    tree.layout(bounds()).unwrap();
    let _ = tree.paint();
    let sibling = tree
        .element_with_key(&incular_widgets::internal::Key::from(11_u64))
        .unwrap();
    assert_eq!(tree.hit_test(Offset::new(11., 5.)), tree.render_id(sibling));
    for width in [80., 5., 75.] {
        calls.set(0);
        let (layouts, cached) = resize(&mut tree, width);
        let actual = tree.paint();
        eprintln!(
            "flow resize: {layouts} laid out, {cached} cached visits, {} constraints",
            calls.get()
        );
        assert_eq!(
            tree.hit_test(Offset::new(width + 1., 5.)),
            tree.render_id(sibling)
        );
        let constraints = calls.get();
        let mut control = WidgetTree::new();
        control.mount(scene(width)).unwrap();
        control.layout(bounds()).unwrap();
        // Retained layers can add identity transforms. Compare actual
        // painted bounds rather than command counts or layer generations.
        let actual = painted_rects(&actual);
        assert_eq!(actual.len(), 128);
        assert_eq!(actual, painted_rects(&control.paint()));
        assert_eq!(actual[1].origin.x, width);
        assert_eq!(constraints, 0);
        assert!(cached < 5);
    }
}

#[test]
fn measured_offstage_child_lays_out_without_changing_its_siblings_then_reveals() {
    use incular_widgets::Offstage;
    let scene = |hidden, width| {
        ltr(Column::new([
            Widget::from(Offstage::new(swatch(width)).offstage(hidden)),
            text("next", 14.),
        ]))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, 10.)).unwrap();
    tree.layout(bounds()).unwrap();
    let _ = tree.paint();
    let (layouts, cached) = resize(&mut tree, 75.);
    eprintln!("offstage resize: {layouts} laid out, {cached} cached visits");
    assert_eq!(
        tree.element_layout_size(swatch_id(&tree)),
        Some(Size::new(75., 18.))
    );
    assert_eq!(geometry(&tree), fresh(scene(true, 75.)));
    tree.update(root, scene(false, 75.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(geometry(&tree), fresh(scene(false, 75.)));
    assert_eq!(layouts, 1);
}

#[test]
fn centered_fixed_box_repositions_its_child_without_revisiting_the_column() {
    use incular_widgets::SizedOverflowBox;
    let scene = |width| {
        ltr(Column::new([
            Widget::from(
                SizedOverflowBox::new(Size::new(100., 30.), swatch(width))
                    .alignment(Alignment::CENTER),
            ),
            text("next", 14.),
        ]))
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene(10.)).unwrap();
    tree.layout(bounds()).unwrap();
    let x = tree.element_bounds(swatch_id(&tree)).unwrap().origin.x;
    let (layouts, _) = resize(&mut tree, 80.);
    assert_eq!(geometry(&tree), fresh(scene(80.)));
    assert_eq!(
        tree.element_bounds(swatch_id(&tree)).unwrap().origin.x,
        x - 35.
    );
    assert_eq!(layouts, 2);
}

#[test]
fn dependent_loose_wrappers_move_the_following_sibling() {
    use incular_widgets::{OverflowBox, OverflowBoxFit};
    for kind in 0..3 {
        let scene = |width| {
            let first: Widget = match kind {
                0 => Align::new(Alignment::TOP_LEFT, swatch(width)).into(),
                1 => OverflowBox::new(swatch(width))
                    .alignment(Alignment::TOP_LEFT)
                    .fit(OverflowBoxFit::DeferToChild)
                    .into(),
                _ => OverflowBox::new(swatch(width))
                    .alignment(Alignment::TOP_LEFT)
                    .fit(OverflowBoxFit::Max)
                    .into(),
            };
            ltr(Row::new([first, text("next", 14.)]))
        };
        let mut tree = WidgetTree::new();
        tree.mount(scene(10.)).unwrap();
        tree.layout(bounds()).unwrap();
        let before = geometry(&tree);
        resize(&mut tree, 80.);
        let after = geometry(&tree);
        assert_eq!(after, fresh(scene(80.)));
        assert_eq!(
            after.last().unwrap().origin.x,
            before.last().unwrap().origin.x + 70.
        );
    }
}

#[test]
fn fixed_origin_still_propagates_a_changed_baseline_to_the_row() {
    use incular_widgets::SizedOverflowBox;
    let scene = |size| {
        ltr(Row::new([
            Widget::from(
                SizedOverflowBox::new(Size::new(100., 60.), text("Ag", size))
                    .alignment(Alignment::TOP_LEFT),
            ),
            text("next", 14.),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Baseline))
    };
    let next = scene(36.);
    let (tree, _) = update(scene(12.), &next);
    let after = geometry(&tree);
    assert_eq!(after, fresh(next));
    assert!(after.last().unwrap().origin.y > fresh(scene(12.)).last().unwrap().origin.y);
}

#[test]
fn bounded_top_left_alignment_still_reports_intrinsic_changes() {
    let scene = |width| {
        ltr(Center::new(IntrinsicWidth::new(Align::new(
            Alignment::TOP_LEFT,
            swatch(width),
        ))))
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene(10.)).unwrap();
    tree.layout(bounds()).unwrap();
    resize(&mut tree, 80.);
    assert_eq!(geometry(&tree), fresh(scene(80.)));
    assert_eq!(
        tree.element_layout_size(swatch_id(&tree)).unwrap().width,
        80.
    );
}

fn painted_rects(list: &incular_rendering::DisplayList) -> Vec<Rect> {
    use incular_rendering::PaintCommand;
    let mut transforms = vec![incular_core::Transform::IDENTITY];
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
            PaintCommand::Rect { rect, .. } => {
                rects.push(transforms.last().unwrap().transform_rect_bbox(*rect));
            }
            _ => {}
        }
    }
    rects
}

#[test]
fn bounded_align_and_max_overflow_ignore_size_until_the_placement_changes() {
    use incular_widgets::OverflowBox;
    for overflow in [true, false] {
        let scene = |width, alignment| -> Widget {
            if overflow {
                OverflowBox::new(swatch(width))
                    .min_width(0.)
                    .min_height(0.)
                    .alignment(alignment)
                    .into()
            } else {
                Align::new(alignment, swatch(width)).into()
            }
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(10., Alignment::TOP_LEFT)).unwrap();
        tree.layout(bounds()).unwrap();
        assert_eq!(resize(&mut tree, 80.).0, 1);
        assert_eq!(geometry(&tree), fresh(scene(80., Alignment::TOP_LEFT)));
        tree.update(swatch_id(&tree), swatch(35.)).unwrap();
        tree.update(root, scene(35., Alignment::CENTER)).unwrap();
        tree.layout(bounds()).unwrap();
        assert_eq!(geometry(&tree), fresh(scene(35., Alignment::CENTER)));
        resize(&mut tree, 50.);
        assert_eq!(geometry(&tree), fresh(scene(50., Alignment::CENTER)));
    }
}

#[test]
fn loose_boundary_refreshes_semantics_and_discards_a_replaced_child() {
    use incular_widgets::Semantics;
    let scene = |width| {
        Widget::from(Align::new(
            Alignment::TOP_LEFT,
            Semantics::new(Padding::all(0., swatch(width))).label("swatch"),
        ))
    };
    let semantic_bounds = |tree: &mut WidgetTree| {
        let _ = tree.paint();
        tree.update_semantics();
        tree.semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("swatch"))
            .unwrap()
            .1
            .bounds
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(10.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(semantic_bounds(&mut tree).size.width, 10.);
    let (layouts, _) = resize(&mut tree, 80.);
    assert_eq!(layouts, 2);
    assert_eq!(semantic_bounds(&mut tree).size.width, 80.);
    tree.update(swatch_id(&tree), swatch(55.)).unwrap();
    let replacement = Widget::from(Align::new(
        Alignment::TOP_LEFT,
        Text::new("replacement").text_direction(TextDirection::Ltr),
    ));
    tree.update(root, replacement.clone()).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(geometry(&tree), fresh(replacement));
    let _ = tree.paint();
    tree.update_semantics();
    assert!(
        !tree
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("swatch"))
    );
}

#[test]
fn pending_loose_resize_does_not_mask_a_positioned_parent_data_change() {
    use incular_widgets::SizedOverflowBox;
    let scene = |left, width| {
        ltr(Stack::new([Widget::from(
            Positioned::new(
                SizedOverflowBox::new(Size::new(100., 30.), swatch(width))
                    .alignment(Alignment::TOP_LEFT),
            )
            .left(left)
            .top(15.),
        )]))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(10., 20.)).unwrap();
    tree.layout(bounds()).unwrap();
    tree.update(swatch_id(&tree), swatch(70.)).unwrap();
    tree.update(root, scene(125., 70.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(geometry(&tree), fresh(scene(125., 70.)));
    let leaf = tree.element_bounds(swatch_id(&tree)).unwrap();
    assert_eq!(leaf.origin.x, 125.);
    assert_eq!(leaf.size.width, 70.);
}

#[test]
fn a_child_replaced_below_a_boundary_leaves_no_ancestor_waiting_for_layout() {
    use incular_widgets::{BoxDecoration, DecoratedBox, RepaintBoundary};
    let scene = |rounded| -> Widget {
        let blue = BoxDecoration::new().color(incular_core::Color::rgba(0, 0, 255, 255));
        let decoration = if rounded {
            blue.border_radius(incular_widgets::BorderRadius::all(
                incular_widgets::Radius::circular(8.),
            ))
        } else {
            blue
        };
        RepaintBoundary::new(ltr(DecoratedBox::empty().decoration(decoration))).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    for rounded in [false, true, false, true] {
        tree.update(root, scene(rounded)).unwrap();
        tree.layout(bounds()).unwrap();
        let render = tree.render_id(root).unwrap();
        assert_eq!(
            tree.render_needs_layout(render),
            Some(false),
            "rounded {rounded}"
        );
        let layouts = tree.diagnostics().layouts;
        tree.layout_for_frame(bounds()).unwrap();
        assert_eq!(tree.diagnostics().layouts, layouts, "an idle frame");
        tree.update_compositor(incular_core::time::Instant::now())
            .unwrap();
        let _ = tree.paint();
        assert!(tree.record_repaint_boundary_for_image(root, 1.).is_some());
    }
}

#[test]
fn a_fitted_child_appears_as_soon_as_it_has_an_area() {
    use incular_widgets::FittedBox;
    let scene = |width| {
        ltr(Center::new(
            SizedBox::square(20.).child(FittedBox::new(swatch(width))),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0.)).unwrap();
    for width in [0., 20., 0., 40.] {
        tree.update(root, scene(width)).unwrap();
        tree.layout(bounds()).unwrap();
        tree.update_compositor(incular_core::time::Instant::now())
            .unwrap();
        let drawn = painted_rects(&tree.paint());
        assert_eq!(drawn.len(), usize::from(width > 0.), "width {width}");
    }
}

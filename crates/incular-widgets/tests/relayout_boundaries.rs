//! Flutter's relayout boundaries: a node under tight constraints re-lays out
//! alone when something inside it changes, unless its parent reads more than
//! its size. Every case compares the incremental result with a tree mounted
//! fresh from the final widget.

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

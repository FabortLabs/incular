//! Evaluates the geometry and descriptions published by actual widgets.

use incular_config::{Alignment, Constraints};
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_scroll::ScrollController;
use incular_semantics::{AccessibilityEvaluation as Rule, AccessibilityIssue as Issue};
use incular_widgets::{
    Align, Center, Column, MergeSemantics, Semantics, SingleChildScrollView, SizedBox, Widget,
    WidgetsApp, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.update_semantics();
}

fn tree(home: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(home).into()).unwrap();
    layout(&mut tree);
    tree
}

fn target(size: f32) -> Semantics {
    Semantics::new(SizedBox::square(size)).container(true)
}

fn minimum(device_pixel_ratio: f32) -> Rule {
    Rule::MinimumTapTarget {
        minimum: Size::new(48., 48.),
        viewport: Rect::from_origin_size(Offset::ZERO, VIEW),
        device_pixel_ratio,
    }
}

fn has_leaf_issue(home: impl Into<Widget>, expected: bool) {
    let tree = tree(home);
    let findings = Rule::UnlabeledLeafNode.evaluate(tree.semantics());
    if expected {
        let [finding] = findings.as_slice() else {
            panic!(
                "expected one retained leaf complaint: {findings:?}\n{}",
                tree.semantics_debug_dump()
            );
        };
        assert_eq!(finding.issue, Issue::MissingLeafDescription);
        assert!(
            finding
                .issue
                .to_string()
                .contains("expected leaf semantics node")
        );
        assert!(tree.semantics().node(finding.node).is_some());
    } else {
        assert!(
            findings.is_empty(),
            "{findings:?}\n{}",
            tree.semantics_debug_dump()
        );
    }
}

#[test]
fn forty_pixels_fails_while_forty_eight_and_hidden_targets_pass() {
    for ratio in [1., 2., 3.] {
        let valid = tree(Center::new(target(48.).label("button").on_tap(|| {})));
        assert!(minimum(ratio).evaluate(valid.semantics()).is_empty());

        let small = tree(Center::new(target(40.).label("button").on_tap(|| {})));
        let findings = minimum(ratio).evaluate(small.semantics());
        let [finding] = findings.as_slice() else {
            panic!("expected one small target: {findings:?}");
        };
        let node = small.semantics().node(finding.node).unwrap();
        assert_eq!(node.label.as_deref(), Some("button"));
        assert_eq!(node.bounds.origin, Offset::new(380., 280.));
        assert_eq!(
            finding.issue,
            Issue::TapTargetTooSmall {
                minimum: Size::new(48., 48.),
                actual: Size::new(40., 40.)
            }
        );
        assert!(finding.issue.to_string().contains("at least 48 × 48"));

        let hidden = tree(Center::new(
            target(40.).label("button").on_tap(|| {}).hidden(true),
        ));
        assert!(minimum(ratio).evaluate(hidden.semantics()).is_empty());
    }
}

#[test]
fn a_tappable_label_or_tooltip_passes_but_not_an_unlabeled_button() {
    for semantics in [
        target(48.).label("button").on_tap(|| {}),
        target(48.).tooltip("hint").on_long_press(|| {}),
        target(48.).text_field(true).on_tap(|| {}),
    ] {
        let tree = tree(Center::new(semantics));
        assert!(Rule::LabeledTapTarget.evaluate(tree.semantics()).is_empty());
    }
    let tree = tree(Center::new(target(48.).on_tap(|| {})));
    let findings = Rule::LabeledTapTarget.evaluate(tree.semantics());
    let [finding] = findings.as_slice() else {
        panic!("{findings:?}")
    };
    assert_eq!(finding.issue, Issue::MissingTapLabel);
    assert!(
        finding
            .issue
            .to_string()
            .contains("expected tappable node to have semantic label")
    );
}

#[test]
fn a_leaf_description_can_be_a_label_value_hint_or_tooltip() {
    for semantics in [
        target(10.).label("test"),
        target(10.).tooltip("test"),
        target(10.).value("test").on_tap(|| {}),
        target(10.).hint("test").on_tap(|| {}),
    ] {
        has_leaf_issue(Center::new(semantics), false);
    }
}

#[test]
fn only_visible_important_leaves_require_an_accessible_name() {
    for semantics in [
        target(10.).on_tap(|| {}),
        target(10.).button(true),
        target(10.).focusable(true),
        target(10.).on_tap(|| {}).label(" \u{feff} "),
        target(10.).label(" \u{feff} "),
    ] {
        has_leaf_issue(Center::new(semantics), true);
    }
    for semantics in [
        target(10.).button(true).hidden(true),
        target(10.),
        target(10.).on_scroll_left(|| {}),
        target(0.).button(true),
    ] {
        has_leaf_issue(Center::new(semantics), false);
    }
}

#[test]
fn parent_and_merge_boundaries_use_the_published_child_descriptions() {
    let labeled: Widget = target(10.).label("Child 1").on_tap(|| {}).into();
    let parent = Semantics::new(Column::new([labeled.clone()]))
        .container(true)
        .explicit_child_nodes(true)
        .on_tap(|| {});
    has_leaf_issue(parent, false);
    has_leaf_issue(MergeSemantics::new(Column::new([labeled])), false);
    has_leaf_issue(
        Center::new(MergeSemantics::new(target(10.).on_tap(|| {}))),
        true,
    );
}

#[test]
fn a_scroll_edge_skips_a_clipped_button_but_checks_its_fully_visible_size() {
    for alignment in [Alignment::TOP_LEFT, Alignment::CENTER] {
        let scroll = ScrollController::new();
        let children: [Widget; 3] = [
            SizedBox::new().height(60.).into(),
            target(40.).label("scroll button").on_tap(|| {}).into(),
            SizedBox::new().height(100.).into(),
        ];
        let child =
            SingleChildScrollView::new(SizedBox::new().width(120.).child(Column::new(children)))
                .controller(scroll.clone());
        let mut tree = tree(Align::new(
            alignment,
            SizedBox::new().width(120.).height(100.).child(child),
        ));
        assert!(scroll.jump_to(70.));
        layout(&mut tree);
        assert!(minimum(2.).evaluate(tree.semantics()).is_empty());
        assert!(scroll.jump_to(40.));
        layout(&mut tree);
        let found = minimum(2.).evaluate(tree.semantics());
        assert_eq!(found.len(), 1, "{found:?}\n{}", tree.semantics_debug_dump());
        let node = tree.semantics().node(found[0].node).unwrap();
        assert_eq!(node.label.as_deref(), Some("scroll button"));
        assert_eq!(node.bounds.size, Size::new(40., 40.));
    }
}

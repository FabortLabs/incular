//! Pinned Flutter parent_data_test.dart: invalid parent-data ownership.

#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    BoxDecoration, Builder, Container, DecoratedBox, Directionality, Expanded, Positioned, Row,
    Stack, Widget,
    internal::{TreeError, WidgetTree},
};

const SUMMARY: &str = "Incorrect use of ParentDataWidget.";

fn scene_stack(child: impl Into<Widget>) -> Stack {
    Stack::new([child.into()]).text_direction(TextDirection::Ltr)
}

fn decorated() -> DecoratedBox {
    DecoratedBox::empty().decoration(BoxDecoration::new().color(Color::rgba(0, 255, 0, 255)))
}

fn attempt(tree: &mut WidgetTree, scene: impl Into<Widget>) -> Result<(), TreeError> {
    let scene = Widget::from(Directionality::new(TextDirection::Ltr, scene));
    if let Some(root) = tree.root() {
        tree.update(root, scene)?;
    } else {
        tree.mount(scene)?;
    }
    tree.layout(Constraints::tight(Size::new(800., 600.)))
}

fn report(error: TreeError, required: &[&str]) {
    let error = error.into_cause();
    assert!(
        matches!(&error, TreeError::LayoutDiagnostics(_)),
        "{error:?}"
    );
    let error = error.to_string();
    assert!(error.starts_with(SUMMARY), "{error}");
    for part in required {
        assert!(error.contains(part), "missing {part:?}:\n{error}");
    }
}

#[test]
fn competing_positioned_edges_and_a_positioned_inside_row_fail_in_the_same_live_tree() {
    let mut tree = WidgetTree::new();
    let inner = || Positioned::new(decorated()).left(7.).top(6.);
    report(
        attempt(
            &mut tree,
            scene_stack(Positioned::new(inner()).top(5.).bottom(8.)),
        )
        .expect_err("nested Positioned writers must not silently overwrite one another"),
        &[
            "Competing ParentDataWidgets are providing parent data to the same RenderObject:",
            "Positioned(left: 7.0, top: 6.0)",
            "Positioned(top: 5.0, bottom: 8.0)",
            "StackParentData",
            "DecoratedBox ← Positioned ← Positioned ← Stack",
        ],
    );
    attempt(&mut tree, Stack::new(Vec::<Widget>::new())).unwrap();
    report(
        attempt(
            &mut tree,
            Builder::new(move |_| {
                Row::new([inner()])
                    .text_direction(TextDirection::Ltr)
                    .into()
            }),
        )
        .expect_err("a Positioned must not apply stack offsets under Row"),
        &[
            "Positioned(left: 7.0, top: 6.0)",
            "StackParentData",
            "incompatible type FlexParentData",
            "currently placed inside a Row widget",
            "DecoratedBox ← Positioned ← Row",
        ],
    );
    attempt(&mut tree, Stack::new(Vec::<Widget>::new())).unwrap();
}

#[test]
fn expanded_cannot_write_flex_parent_data_into_a_stack_even_under_a_row() {
    let mut tree = WidgetTree::new();
    let row =
        Row::new([scene_stack(Expanded::new(Container::new()))]).text_direction(TextDirection::Ltr);
    report(
        attempt(&mut tree, row)
            .expect_err("a Flex outside a Stack does not make that Stack a Flex owner"),
        &[
            "Expanded(flex: 1)",
            "FlexParentData",
            "incompatible type StackParentData",
            "currently placed inside a Stack widget",
            "Expanded ← Stack ← Row",
        ],
    );
}

#[test]
fn the_same_parent_data_family_conflicts_even_when_one_writer_is_generated() {
    use incular_widgets::PositionedDirectional;

    let mut tree = WidgetTree::new();
    let inner = || Positioned::new(decorated()).left(7.).top(6.);
    for outer in [
        Widget::from(PositionedDirectional::new(inner()).bottom(8.)),
        Widget::from(Builder::new(move |_| {
            Positioned::new(inner()).bottom(8.).into()
        })),
    ] {
        report(
            attempt(&mut tree, scene_stack(outer)).expect_err("competing Stack parent data"),
            &[
                "Competing ParentDataWidgets are providing parent data to the same RenderObject:",
                "Positioned(left: 7.0, top: 6.0)",
                "Positioned(bottom: 8.0)",
                "StackParentData",
                "DecoratedBox ← Positioned ← Positioned",
            ],
        );
        attempt(&mut tree, scene_stack(decorated())).unwrap();
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn tight_flexible_does_not_report_its_writer_as_expanded() {
    use incular_config::FlexFit;
    use incular_widgets::{Flexible, SizedBox};

    for (widget, name) in [
        (
            Widget::from(Flexible::new(SizedBox::shrink()).fit(FlexFit::Tight)),
            "Flexible",
        ),
        (Widget::from(Expanded::new(SizedBox::shrink())), "Expanded"),
    ] {
        let mut tree = WidgetTree::new();
        let error = attempt(&mut tree, scene_stack(widget)).unwrap_err();
        report(
            error,
            &[
                &format!("{name}(flex: 1)"),
                "FlexParentData",
                "StackParentData",
            ],
        );
    }
}

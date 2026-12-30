//! Layout errors name the widget, its line, what it received and the fix.
//! Release builds neither run most of these checks nor record lines.
#![cfg(debug_assertions)]

use std::cell::RefCell;
use std::rc::Rc;

use incular_config::{Constraints, MainAxisAlignment, TextDirection};
use incular_core::{FlutterError, Size};
use incular_widgets::internal::{TreeError, WidgetTree};
use incular_widgets::{
    Builder, Center, Column, Directionality, Expanded, Flexible, GridView, LayoutError, ListBody,
    ListView, NestedScrollView, OverflowBar, PageView, Row, SingleChildScrollView, SizedBox,
    Sliver, SliverToBoxAdapter, Spacer, Stack, Text, UnconstrainedBox, Widget, Wrap,
};

fn layout(widget: impl Into<Widget>) -> Result<(), TreeError> {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(400., 300.)))
}

fn layout_error(widget: impl Into<Widget>) -> LayoutError {
    match layout(widget) {
        Err(TreeError::Layout(error)) => *error,
        other => panic!("expected a layout error, got {other:?}"),
    }
}

/// Paints `widget` and returns what overflowed, as reported to the console.
fn overflow(widget: impl Into<Widget>) -> String {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let sink = reports.clone();
    let widget = widget.into();
    FlutterError::with_error_handler(
        move |details| {
            let error = details.flutter_error().expect("a framework error");
            sink.borrow_mut().push(error.to_string());
        },
        || {
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
                .unwrap();
            tree.layout(Constraints::tight(Size::new(400., 300.)))
                .unwrap();
            drop(tree.paint());
        },
    );
    let mut reports = reports.take();
    assert_eq!(reports.len(), 1, "{reports:?}");
    reports.remove(0)
}

/// `at tests/file.rs:LINE`, without the column.
fn at(line: u32) -> String {
    format!(" at {}:{line}:", file!())
}

#[test]
fn a_list_in_a_column_says_where_it_is_and_what_to_wrap() {
    let line = line!() + 1;
    let error = layout_error(Column::new([ListView::new([Text::new("row")])]));
    assert_eq!(error.widget.name, "ListView");
    assert_eq!(error.unlimited_by.as_ref().unwrap().name, "Column");
    assert_eq!(error.constraints.max_width(), 400.);
    assert!(matches!(error.cause, TreeError::UnboundedViewport(_)));
    let text = error.to_string();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines[0].ends_with("it fills its height, but the height is unlimited"));
    assert_eq!(
        lines[1],
        "  received: width 0 to 400, height 0 to unlimited"
    );
    assert_eq!(
        lines[3],
        "  fix: wrap the ListView in Expanded to fill the rest of the Column, or set \
         shrink_wrap(true) on the ListView if it is short"
    );
    assert!(
        lines[0].starts_with(&format!("ListView{}", at(line))),
        "{text}"
    );
    assert!(
        lines[2].starts_with(&format!("  unlimited by: Column{}", at(line))),
        "{text}"
    );
}

#[test]
fn the_advice_wraps_the_child_the_column_sees() {
    let error = layout_error(Column::new([Center::new(ListView::new([Text::new(
        "row",
    )]))]));
    let fix = error.fix.unwrap();
    assert!(fix.starts_with("wrap the Center in Expanded"), "{fix}");

    // A component has no name of its own.
    let error = layout_error(Column::new([
        Widget::from(Text::new("title")),
        Builder::new(|_| ListView::new([Text::new("row")]).into()).into(),
    ]));
    let fix = error.fix.unwrap();
    assert!(fix.starts_with("wrap children[1] in Expanded"), "{fix}");
}

#[test]
fn a_scroll_view_in_a_scroll_view_is_told_to_scroll_once() {
    let error = layout_error(SingleChildScrollView::new(Column::new([ListView::new([
        Text::new("row"),
    ])])));
    assert_eq!(error.unlimited_by.unwrap().name, "SingleChildScrollView");
    assert!(error.fix.unwrap().contains("one CustomScrollView"));
}

#[test]
fn every_scroll_view_has_the_name_it_was_written_with() {
    let line = line!() + 1;
    let grid = layout_error(Column::new([GridView::count(2, [Text::new("cell")])]));
    let text = grid.widget.to_string();
    assert!(text.starts_with(&format!("GridView{}", at(line))), "{text}");
    let page = layout_error(Row::new([PageView::new([Text::new("page")])]));
    assert_eq!(page.widget.name, "PageView");
    assert!(page.widget.within.is_empty());
    // It cannot shrink, so nothing suggests that.
    assert_eq!(
        page.fix.unwrap(),
        "wrap the PageView in Expanded to fill the rest of the Row"
    );
}

#[test]
fn a_flexible_child_without_a_limit_is_named_with_its_place() {
    let error = layout_error(SingleChildScrollView::new(Column::new([
        Widget::from(Text::new("title")),
        Expanded::new(Text::new("body")).into(),
    ])));
    assert!(matches!(
        error.cause,
        TreeError::UnboundedFlex {
            dimension: "height",
            child_index: 1,
            ..
        }
    ));
    assert!(error.problem.starts_with("children[1] (Expanded"));
    assert!(
        error
            .fix
            .unwrap()
            .starts_with("remove the Expanded, Flexible or Spacer")
    );

    let error = layout_error(Column::new([Column::new([Spacer::new()])]));
    assert_eq!(
        error.fix.unwrap(),
        "wrap the inner Column in Expanded to fill the rest of the outer one"
    );
}

#[test]
fn a_misplaced_expanded_names_its_parent() {
    let error = layout_error(Stack::new([Expanded::new(Text::new("body"))]));
    assert_eq!(error.widget.name, "Expanded");
    assert!(
        error.problem.starts_with(
            "it only works directly inside a Row, Column or Flex, but its parent is Stack"
        ),
        "{error}"
    );
    let error = layout_error(Column::new([Expanded::new(Expanded::new(Text::new("a")))]));
    assert_eq!(error.fix.unwrap(), "remove one Expanded");
}

#[test]
fn a_list_body_explains_both_of_its_axes() {
    let error = layout_error(ListBody::new([Text::new("row")]));
    assert_eq!(
        error.problem,
        "it needs an unlimited height, but the height is limited"
    );
    let error = layout_error(Row::new([SingleChildScrollView::new(ListBody::new([
        Text::new("row"),
    ]))]));
    assert_eq!(
        error.problem,
        "it fills its width, but the width is unlimited"
    );
    assert_eq!(error.unlimited_by.unwrap().name, "Row");
}

#[test]
fn a_widget_is_reported_at_its_own_constructor() {
    let line = line!() + 2;
    let error = layout_error(Center::new(SingleChildScrollView::new(
        Column::new([Spacer::new()])
            .spacing(4.)
            .main_axis_alignment(MainAxisAlignment::End),
    )));
    let source = error.widget.source.expect("debug builds record the line");
    assert_eq!((source.file(), source.line()), (file!(), line));
}

/// A widget that a helper returned keeps the helper's line, and one that has
/// no line of its own is placed by the closest widget that has.
#[test]
fn widgets_without_a_line_are_placed_by_the_widget_around_them() {
    let children = vec![Widget::from(Text::new("plain"))];
    let error = layout_error(Row::builder().children([ListView::new(children)]).build());
    let site = error.widget;
    assert_eq!(site.name, "ListView");
    assert_eq!(site.within, ["Row", "a component"]);
    assert!(site.source.is_some());
}

#[test]
fn an_overflow_names_the_limit_and_the_largest_child() {
    let line = line!() + 1;
    let row = Row::new([SizedBox::square(30.), SizedBox::square(110.)]);
    let text = overflow(Center::new(SizedBox::new().width(100.).child(row)));
    let lines: Vec<_> = text.lines().collect();
    assert!(lines[0].starts_with(&format!("Row{}", at(line))), "{text}");
    assert!(lines[0].ends_with("overflowed by 40 pixels on the right."));
    assert_eq!(lines[1], "  received: width 100, height 0 to 300");
    assert!(lines[2].starts_with("  limited by: SizedBox"), "{text}");
    assert!(
        lines[3].starts_with("  largest child: children[1] (SizedBox"),
        "{text}"
    );
    assert!(lines[3].ends_with("width 110"), "{text}");
    assert_eq!(
        lines[4],
        "  fix: wrap children[1] in Expanded so it takes only the space that is left, or \
         replace the Row with Wrap to continue on a new line"
    );
    assert_eq!(lines.len(), 5);
}

#[test]
fn overflow_advice_fits_the_content() {
    let text = overflow(Row::new([Text::new("long ".repeat(60))]));
    assert!(text.contains("in Expanded so its text wraps"), "{text}");
    // The window is what limits it, and no widget is to blame.
    assert!(!text.contains("limited by"), "{text}");

    let text = overflow(Column::new([SizedBox::new().height(400.)]));
    assert!(
        text.contains("put the Column in a SingleChildScrollView"),
        "{text}"
    );
    let text = overflow(Column::new([SizedBox::shrink(), SizedBox::shrink()]).spacing(500.));
    assert!(text.contains("reduce the spacing"), "{text}");
    let text = overflow(Center::new(
        SizedBox::square(50.).child(UnconstrainedBox::new(SizedBox::square(90.))),
    ));
    assert!(text.starts_with("UnconstrainedBox at "), "{text}");
}

/// Following the advice has to work: an `Expanded` fails in a scroll view and
/// in a `Wrap`, where before only stripes were drawn.
#[test]
fn overflow_advice_accounts_for_children_that_fill() {
    let children = |fills: bool| {
        let middle: Widget = if fills {
            Builder::new(|_| Expanded::new(SizedBox::square(1.)).into()).into()
        } else {
            SizedBox::square(1.).into()
        };
        [
            SizedBox::square(200.).into(),
            middle,
            SizedBox::square(250.).into(),
        ]
    };
    let text = overflow(Column::new(children(true)));
    assert!(
        text.ends_with(
            "fix: wrap children[2] in Expanded so it takes only the space that is left, or \
             remove every Expanded, Flexible and Spacer in it and put the Column in a \
             SingleChildScrollView"
        ),
        "{text}"
    );
    layout(SingleChildScrollView::new(Column::new(children(true)))).unwrap_err();
    layout(SingleChildScrollView::new(Column::new(children(false)))).unwrap();
    layout(Row::new(children(true))).unwrap();
    layout_error(Wrap::new(children(true)));

    // A second Expanded around a Flexible would fail too.
    let text = overflow(Row::new([Flexible::new(SizedBox::square(500.)).flex(0)]));
    assert!(text.contains("give children[0] a flex above 0"), "{text}");
}

#[test]
fn an_overflow_bar_is_told_about_its_width() {
    let error = layout_error(SingleChildScrollView::new(Row::new([OverflowBar::new([
        Text::new("OK"),
    ])
    .alignment(MainAxisAlignment::End)])));
    assert_eq!(error.unlimited_by.unwrap().name, "Row");
    assert_eq!(
        error.fix.unwrap(),
        "wrap the OverflowBar in Expanded to fill the rest of the Row"
    );
}

#[test]
fn a_nested_scroll_view_keeps_its_name_and_cannot_shrink() {
    let slivers = || vec![Box::new(SliverToBoxAdapter::new(SizedBox::shrink())) as Box<dyn Sliver>];
    let fixed = NestedScrollView::new(slivers(), SizedBox::shrink());
    let built = NestedScrollView::new(slivers(), SizedBox::shrink())
        .header_sliver_builder(move |_, _| slivers());
    for view in [fixed, built] {
        let error = layout_error(Column::new([view]));
        assert_eq!(error.widget.name, "NestedScrollView");
        assert!(error.widget.within.is_empty(), "{error}");
        assert_eq!(
            error.fix.unwrap(),
            "wrap the NestedScrollView in Expanded to fill the rest of the Column"
        );
    }
}

/// `unwrap()` and the simulation's failure show the `Debug` text.
#[test]
fn debug_output_is_the_explanation() {
    let error = layout_error(Column::new([ListView::new([Text::new("row")])]));
    assert_eq!(format!("{error:?}"), error.to_string());
}

/// The line is a detail of a widget, not a reason to build it again.
#[test]
fn where_a_widget_was_written_does_not_change_it() {
    let a = Column::new([Text::new("same")]);
    let b = Column::new([Text::new("same")]);
    assert_eq!(a, b);
    assert_eq!(Widget::from(a), Widget::from(b));
}

#[test]
fn an_error_outside_layout_is_not_wrapped() {
    let error = TreeError::Layout(Box::new(layout_error(Column::new([Column::new([
        Spacer::new(),
    ])]))));
    assert!(matches!(error.cause(), TreeError::UnboundedFlex { .. }));
    let other = TreeError::WindowUnknown;
    assert_eq!(other.cause(), &TreeError::WindowUnknown);
    assert!(
        layout(Column::new([Text::new("fits")]).main_axis_alignment(MainAxisAlignment::Start))
            .is_ok()
    );
}

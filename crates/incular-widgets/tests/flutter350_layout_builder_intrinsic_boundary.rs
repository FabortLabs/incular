//! A constraint-dependent LayoutBuilder cannot run during a speculative measure.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Center, Expanded, IndexedStack, IntrinsicWidth, LayoutBuilder, Positioned, Row, SizedBox,
    Stack, Widget,
    internal::{Key, TreeError, WidgetTree},
};

const INTRINSIC: &str = "LayoutBuilder does not support returning intrinsic dimensions.";
const INTRINSIC_REASON: &str = "Calculating the intrinsic dimensions would require running the layout callback speculatively, which might mutate the live render object tree.";
const DRY: &str = "The _RenderLayoutBuilder class does not support dry layout.";
const DRY_REASON: &str = "Calculating the dry layout would require running the layout callback speculatively, which might mutate the live render object tree.";

fn bounds() -> Constraints {
    Constraints::tight(Size::new(100., 20.))
}

fn builder(calls: &Rc<RefCell<Vec<Constraints>>>) -> Widget {
    let calls = calls.clone();
    Widget::from(LayoutBuilder::new(move |_, bounds| {
        calls.borrow_mut().push(bounds);
        SizedBox::new().width(42.).height(10.).into()
    }))
    .with_key("builder")
}

#[test]
#[cfg(debug_assertions)]
fn mounted_intrinsic_width_rejects_speculative_layout_builder_execution_even_inside_flex() {
    for in_flex in [false, true] {
        let calls = Rc::default();
        let mut tree = WidgetTree::new();
        let dynamic = builder(&calls);
        let child = if in_flex {
            Row::new([Expanded::new(dynamic)])
                .text_direction(TextDirection::Ltr)
                .into()
        } else {
            dynamic
        };
        tree.mount(Center::new(IntrinsicWidth::new(child)).into())
            .unwrap();
        let error = tree.layout(bounds()).unwrap_err().into_cause();
        assert!(matches!(error, TreeError::LayoutDiagnostics(_)));
        assert_eq!(
            error.to_string(),
            format!("{INTRINSIC}\n{INTRINSIC_REASON}")
        );
        assert!(calls.borrow().is_empty(), "speculative size ran app code");
    }
}

#[test]
fn tight_width_calls_the_builder_once_and_checked_queries_do_not_call_it_again() {
    let calls = Rc::default();
    let mut tree = WidgetTree::new();
    tree.mount(IntrinsicWidth::new(builder(&calls)).into())
        .unwrap();
    tree.layout(bounds()).unwrap();

    let element = tree.element_with_key(&Key::from("builder")).unwrap();
    let render = tree.render_id(element).unwrap();
    assert_eq!(*calls.borrow(), [bounds()]);
    assert_eq!(
        tree.element_layout_size(element),
        Some(Size::new(100., 20.))
    );

    for value in [
        tree.try_min_intrinsic_width(render, 20.),
        tree.try_max_intrinsic_width(render, 20.),
        tree.try_min_intrinsic_height(render, 100.),
        tree.try_max_intrinsic_height(render, 100.),
    ] {
        assert_eq!(
            value.unwrap_err().to_string(),
            format!("{INTRINSIC}\n{INTRINSIC_REASON}")
        );
    }
    assert_eq!(
        tree.try_dry_layout_size(render, bounds())
            .unwrap_err()
            .to_string(),
        format!("{DRY}\n{DRY_REASON}"),
    );
    assert_eq!(tree.max_intrinsic_width(render, 20.), None);
    assert_eq!(tree.dry_layout_size(render, bounds()), None);
    assert_eq!(*calls.borrow(), [bounds()]);
}

fn stack_fixture(indexed: bool, dynamic: Widget) -> Widget {
    let children = [
        Widget::from(SizedBox::new().width(30.).height(10.)),
        dynamic,
    ];
    if indexed {
        IndexedStack::new(children)
            .text_direction(TextDirection::Ltr)
            .index(1)
            .into()
    } else {
        Stack::new(children)
            .text_direction(TextDirection::Ltr)
            .into()
    }
}

#[test]
#[cfg(debug_assertions)]
fn participating_stack_children_cannot_run_a_layout_builder_speculatively() {
    for (indexed, all_null_position) in [(false, false), (false, true), (true, false)] {
        let calls = Rc::default();
        let dynamic = builder(&calls);
        let dynamic = if all_null_position {
            Positioned::new(dynamic).into()
        } else {
            dynamic
        };
        let mut tree = WidgetTree::new();
        tree.mount(Center::new(IntrinsicWidth::new(stack_fixture(indexed, dynamic))).into())
            .unwrap();
        let error = tree.layout(bounds()).unwrap_err().into_cause();
        assert_eq!(
            error.to_string(),
            format!("{INTRINSIC}\n{INTRINSIC_REASON}")
        );
        assert!(
            calls.borrow().is_empty(),
            "speculative sizing ran the builder"
        );
    }
}

#[test]
fn positioned_stack_children_only_run_during_real_layout() {
    for indexed in [false, true] {
        let calls = Rc::default();
        let dynamic = Positioned::new(builder(&calls)).left(3.).top(0.).width(17.);
        let mut tree = WidgetTree::new();
        let intrinsic = Widget::from(IntrinsicWidth::new(stack_fixture(indexed, dynamic.into())))
            .with_key("intrinsic");
        tree.mount(Center::new(intrinsic).into()).unwrap();
        tree.layout(bounds()).unwrap();
        let id = tree.element_with_key(&Key::from("builder")).unwrap();
        assert_eq!(
            calls.borrow().as_slice(),
            [Constraints::new(17., 17., 0., f32::INFINITY)]
        );
        assert_eq!(tree.element_layout_size(id), Some(Size::new(17., 10.)));
        let intrinsic = tree.element_with_key(&Key::from("intrinsic")).unwrap();
        assert_eq!(
            tree.element_layout_size(intrinsic),
            Some(Size::new(30., 10.))
        );
    }
}

#[test]
#[cfg(debug_assertions)]
fn intrinsic_overflow_bar_height_never_executes_a_layout_builder_to_find_the_wrap_threshold() {
    use incular_widgets::{IntrinsicHeight, OverflowBar};

    let calls = Rc::default();
    let bar = OverflowBar::new([builder(&calls)]).text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::new();
    tree.mount(IntrinsicHeight::new(bar).into()).unwrap();
    let error = tree
        .layout(Constraints::at_most(100., 100.))
        .unwrap_err()
        .into_cause();
    assert_eq!(
        error.to_string(),
        format!("{INTRINSIC}\n{INTRINSIC_REASON}")
    );
    assert!(calls.borrow().is_empty());
}

#[test]
#[cfg(debug_assertions)]
fn fitted_box_must_not_execute_a_layout_builder_during_an_intrinsic_probe() {
    use incular_widgets::FittedBox;

    let calls = Rc::default();
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(IntrinsicWidth::new(FittedBox::new(builder(&calls)))).into())
        .unwrap();
    let error = tree.layout(bounds()).unwrap_err().into_cause();
    assert_eq!(
        error.to_string(),
        format!("{INTRINSIC}\n{INTRINSIC_REASON}")
    );
    assert!(calls.borrow().is_empty());
}

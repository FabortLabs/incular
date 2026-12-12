//! Flutter's `View.of` and `View.maybeOf`.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{FlutterError, Size};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    LayoutBuilder, LookupBoundary, View, ViewController, ViewId, ViewMetrics, Widget,
};

fn mount(widget: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree
}

#[test]
fn a_descendant_finds_the_nearest_view() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = {
        let seen = seen.clone();
        Widget::from(LayoutBuilder::new(move |context, _| {
            seen.borrow_mut()
                .push(View::maybe_of(context).map(|view| view.id));
            Widget::box_(Size::new(1., 1.), incular_core::Color::WHITE)
        }))
    };
    let inner = View::new(ViewId::new(7), probe.clone());
    let _tree = mount(View::new(ViewId::new(3), inner).into());
    let _bare = mount(probe);
    assert_eq!(*seen.borrow(), [Some(ViewId::new(7)), None]);
}

#[test]
fn a_view_change_reaches_its_dependents() {
    let controller = ViewController::new(
        ViewId::new(1),
        ViewMetrics::new(100, 100, 1.),
        Default::default(),
    );
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let probe = {
        let sizes = sizes.clone();
        Widget::from(LayoutBuilder::new(move |context, _| {
            sizes
                .borrow_mut()
                .push(View::of(context).metrics.logical_size());
            Widget::box_(Size::new(1., 1.), incular_core::Color::WHITE)
        }))
    };
    let mut tree = mount(View::with_controller(controller.clone(), probe).into());
    controller.update_metrics(ViewMetrics::new(200, 100, 2.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(
        *sizes.borrow(),
        [Size::new(100., 100.), Size::new(100., 50.)]
    );
}

/// Mounts `widget` and returns the errors the framework reported, the
/// way Flutter's widget tester collects a builder's exception.
fn reported_errors(widget: Widget) -> Vec<String> {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let sink = reports.clone();
    FlutterError::with_error_handler(
        // The report wraps long lines; compare the words.
        move |details| {
            let text = details.to_string();
            let words = text.split_whitespace().collect::<Vec<_>>();
            sink.borrow_mut().push(words.join(" "));
        },
        || drop(mount(widget)),
    );
    reports.take()
}

#[test]
fn view_of_without_a_view_reports_an_error_as_flutter_throws() {
    let reports = reported_errors(Widget::from(LayoutBuilder::new(|context, _| {
        let _ = View::of(context);
        Widget::box_(Size::new(1., 1.), incular_core::Color::WHITE)
    })));
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].contains("View::of was called with a context that has no View ancestor"),
        "{reports:?}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn view_of_diagnoses_a_hidden_view_instead_of_a_missing_view() {
    let target = LayoutBuilder::new(|context, _| {
        assert!(View::maybe_of(context).is_none());
        let _ = View::of(context);
        Widget::box_(Size::new(1., 1.), incular_core::Color::WHITE)
    });
    let reports = reported_errors(View::new(ViewId::new(3), LookupBoundary::new(target)).into());
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0]
            .contains("does have a View widget ancestor, but it is hidden by a LookupBoundary"),
        "{reports:?}"
    );
}

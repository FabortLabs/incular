//! Completion callbacks on PageView's app-supplied child delegate.
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, PageController, PageView, SizedBox, SliverChildDelegate, Widget,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Page(usize),
    Layout(usize, usize),
}

struct Pages {
    count: usize,
    history: Rc<RefCell<Vec<Event>>>,
}

impl SliverChildDelegate for Pages {
    fn build(&self, index: usize) -> Option<Widget> {
        (index < self.count).then(|| {
            self.history.borrow_mut().push(Event::Page(index));
            Widget::from(SizedBox::new().height(300.)).with_key(index as u64)
        })
    }

    fn estimated_child_count(&self) -> usize {
        self.count
    }

    fn did_finish_layout(&self, first_index: usize, last_index: usize) {
        self.history
            .borrow_mut()
            .push(Event::Layout(first_index, last_index));
    }
}

fn view(
    controller: &PageController,
    count: usize,
    history: &Rc<RefCell<Vec<Event>>>,
    implicit: bool,
) -> Widget {
    let rows = Pages {
        count,
        history: history.clone(),
    };
    let view = PageView::custom(rows)
        .controller(controller.clone())
        .scroll_direction(Axis::Vertical)
        .pad_ends(false)
        .allow_implicit_scrolling(implicit);
    Directionality::new(TextDirection::Ltr, view).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn custom_pages_report_the_retained_range_after_mount_and_after_a_jump() {
    use Event::{Layout, Page};
    let controller = PageController::new().with_viewport_fraction(0.25);
    let history = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(view(&controller, 8, &history, false)).unwrap();
    assert!(history.borrow().is_empty());
    frame(&mut runtime);
    assert_eq!(
        history.borrow().as_slice(),
        &[Page(0), Page(1), Page(2), Page(3), Layout(0, 3)]
    );
    history.borrow_mut().clear();

    assert!(controller.jump_to(300.));
    frame(&mut runtime);
    assert_eq!(
        history.borrow().as_slice(),
        &[Page(4), Page(5), Layout(2, 5)]
    );
    assert_eq!(controller.offset(), 300.);
}

#[test]
fn an_empty_custom_pager_still_reports_completion_without_building_a_page() {
    let controller = PageController::new().with_viewport_fraction(0.25);
    let history = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(view(&controller, 0, &history, false)).unwrap();
    frame(&mut runtime);
    assert_eq!(history.borrow().as_slice(), &[Event::Layout(0, 0)]);
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn initial_layout_reports_cached_pages_and_transform_only_scroll_does_not_fake_layout() {
    use Event::{Layout, Page};
    let controller = PageController::new().with_viewport_fraction(0.25);
    let history = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(view(&controller, 8, &history, true)).unwrap();
    frame(&mut runtime);
    let expected: Vec<_> = (0..8).map(Page).chain([Layout(0, 7)]).collect();
    assert_eq!(*history.borrow(), expected);
    history.borrow_mut().clear();
    assert!(controller.jump_to(300.));
    frame(&mut runtime);
    assert!(history.borrow().is_empty());
    assert_eq!(controller.offset(), 300.);
    let tree = runtime.tree();
    let child = tree.element_with_key(&2_u64.into()).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().origin.y, 0.);
}

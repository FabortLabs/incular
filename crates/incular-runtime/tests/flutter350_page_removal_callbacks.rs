use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{
    Navigator, Page, PageKey, PageRouteBuilder, RouteAnimation, RouteTransition,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Stack, Widget};

const SIZE: Size = Size {
    width: 120.,
    height: 80.,
};
const DURATION: Duration = Duration::from_millis(300);

fn color(index: u8) -> Color {
    Color::rgba(index + 1, 7, 12, 255)
}

fn page(index: u8) -> Page {
    let name = format!("page{index}");
    Page::new(&name, Widget::box_(SIZE, color(index)))
        .key(PageKey::new(&name).unwrap())
        .transition(RouteTransition::Animated(RouteAnimation::new(
            DURATION,
            DURATION,
            |_, _, child| child,
        )))
}

fn paints(list: &DisplayList, index: u8) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color: actual, .. } if *actual == color(index)
        )
    })
}

struct Host {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    start: Instant,
}

impl Host {
    fn new(navigator: Navigator) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        let start = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(SIZE), start)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self {
            navigator,
            runtime,
            outlet,
            start,
        }
    }

    fn frame(&mut self, ms: u64) -> DisplayList {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(SIZE),
            self.start + Duration::from_millis(ms),
        )
        .unwrap()
        .0
    }

    fn settled(&mut self, ms: u64) -> DisplayList {
        self.frame(ms);
        self.frame(ms + 301);
        self.frame(ms + 302)
    }
}

#[test]
fn declarative_replacing_or_shortening_the_page_list_never_reports_imperative_removal() {
    let navigator = Navigator::new();
    navigator.set_pages([page(0)]).unwrap();
    let removed = Rc::new(RefCell::new(Vec::new()));
    navigator.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });
    let mut host = Host::new(navigator);
    assert!(paints(&host.frame(0), 0));
    for (ms, pages, visible) in [
        (16, vec![0, 1, 2, 3], 3),
        (32, vec![0, 4, 5, 6], 6),
        (400, vec![0, 4, 5], 5),
        (750, vec![0], 0),
    ] {
        host.navigator
            .set_pages(pages.into_iter().map(page))
            .unwrap();
        let paint = if visible == 3 {
            host.frame(ms)
        } else {
            host.settled(ms)
        };
        assert!(paints(&paint, visible));
        assert!(removed.borrow().is_empty());
    }
}

fn verify_imperative_removal(replace: bool) {
    let navigator = Navigator::new();
    let configured = Rc::new(RefCell::new(vec![page(0), page(1)]));
    navigator.set_pages(configured.borrow().clone()).unwrap();
    let removed = Rc::new(RefCell::new(Vec::<Page>::new()));
    navigator.set_on_did_remove_page({
        let removed = removed.clone();
        let configured = configured.clone();
        move |page| {
            configured
                .borrow_mut()
                .retain(|current| current.key != page.key);
            removed.borrow_mut().push(page);
        }
    });
    let mut host = Host::new(navigator);
    assert!(paints(&host.settled(0), 1));

    // A retained declarative update must deliver the newest configuration.
    configured.borrow_mut()[1].request_focus = Some(false);
    host.navigator
        .set_pages(configured.borrow().clone())
        .unwrap();
    assert!(paints(&host.frame(320), 1));

    if replace {
        host.navigator
            .replace(PageRouteBuilder::new("imperative", Widget::box_(SIZE, color(2))).build())
            .unwrap();
    } else {
        host.navigator.pop().unwrap();
    }
    assert_eq!(
        removed.borrow().len(),
        1,
        "callback before any paint or animation tick"
    );
    assert_eq!(removed.borrow()[0].name, "page1");
    assert_eq!(removed.borrow()[0].key, page(1).key);
    assert_eq!(removed.borrow()[0].request_focus, Some(false));

    host.frame(336);
    host.navigator
        .set_pages(configured.borrow().clone())
        .unwrap();
    let final_paint = host.settled(352);
    assert!(paints(&final_paint, if replace { 2 } else { 0 }));
    assert!(!paints(&final_paint, 1));
    assert_eq!(removed.borrow().len(), 1);
}

#[test]
fn popping_a_page_reports_it_once_before_reverse_animation_settles() {
    verify_imperative_removal(false);
}

#[test]
fn replacing_a_page_reports_it_once_before_the_new_animation_settles() {
    verify_imperative_removal(true);
}

#[test]
fn completing_without_pop_does_not_deliver_the_page_callback() {
    let navigator = Navigator::new();
    let removed = Rc::new(RefCell::new(Vec::new()));
    navigator.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });
    navigator.set_pages([page(0), page(1)]).unwrap();
    let top = navigator.current().unwrap().id;
    assert_eq!(navigator.remove_route(top).unwrap().id, top);
    assert!(removed.borrow().is_empty());
    navigator.set_pages([page(0), page(1)]).unwrap();
    navigator.push_and_remove_until(
        PageRouteBuilder::new("new", Stack::new([] as [Widget; 0])).build(),
        |_| false,
    );
    assert!(removed.borrow().is_empty());
}

#[test]
fn guarded_and_local_pops_do_not_report_removal_and_clearing_the_callback_works() {
    use incular_navigation::{LocalHistoryEntry, PopDecision, PopResult};
    use std::cell::Cell;
    let navigator = Navigator::new();
    navigator.set_pages([page(0), page(1)]).unwrap();
    let count = Rc::new(Cell::new(0));
    navigator.set_on_did_remove_page({
        let count = count.clone();
        move |_| count.set(count.get() + 1)
    });
    let top = navigator.current().unwrap().id;
    navigator.set_pop_guard(|_| PopDecision::Deny);
    assert!(matches!(navigator.maybe_pop(), PopResult::Blocked));
    assert_eq!(count.get(), 0);
    navigator.set_pop_guard(|_| PopDecision::Allow);
    assert!(navigator.add_local_history_entry(top, LocalHistoryEntry::new(|| {})));
    assert!(matches!(navigator.maybe_pop(), PopResult::HandledLocally));
    assert_eq!(count.get(), 0);
    assert_eq!(navigator.pop().unwrap().id, top);
    assert_eq!(count.get(), 1);
    navigator.clear_on_did_remove_page();
    navigator.pop().unwrap();
    assert_eq!(count.get(), 1);
}

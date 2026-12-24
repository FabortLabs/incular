//! A screen reader returns to where it was when a page closes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_platform::SemanticsEvent;
use incular_runtime::{RouteOutlet, Runtime};
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{Focus, FocusNode, Semantics, SizedBox, Stack, Widget};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(320., 240.))
}

fn find_label(runtime: &Runtime, label: &str) -> Option<SemanticNodeId> {
    runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(label))
        .map(|(id, _)| id)
}

fn item(label: &str) -> Semantics {
    Semantics::new(SizedBox::expand())
        .container(true)
        .label(label)
}

struct App {
    runtime: Runtime,
    navigator: Navigator,
    outlet: Rc<RefCell<RouteOutlet>>,
    start: Instant,
    keyboard: FocusNode,
    /// How often the remembered item heard that it is read.
    gains: Rc<Cell<u32>>,
    requests: Rc<RefCell<Vec<Option<SemanticNodeId>>>>,
}

impl App {
    fn new(platform: TargetPlatform, browser: bool) -> Self {
        let gains = Rc::new(Cell::new(0));
        let keyboard = FocusNode::new();
        let children: [Widget; 3] = [
            item("Remembered")
                .on_did_gain_accessibility_focus({
                    let gains = gains.clone();
                    move || gains.set(gains.get() + 1)
                })
                .into(),
            // Reading an item without a handler counts as well.
            item("Other").into(),
            Focus::new(SizedBox::new().width(10.).height(10.))
                .node(keyboard.clone())
                .autofocus(true)
                .into(),
        ];
        let navigator = Navigator::new();
        navigator.push(PageRouteBuilder::new("/", Stack::new(children)).build());
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        runtime.set_text_target_platform(platform);
        runtime.set_browser_text_input(browser);
        runtime.set_platform_semantics_enabled(true);
        let requests = Rc::new(RefCell::new(Vec::new()));
        runtime.set_semantics_event_handler(Some(Rc::new({
            let requests = requests.clone();
            move |node, event| {
                assert_eq!(event, SemanticsEvent::Focus);
                requests.borrow_mut().push(node);
            }
        })));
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
        runtime.run_frame_at(constraints(), start).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut app = Self {
            runtime,
            navigator,
            outlet,
            start,
            keyboard,
            gains,
            requests,
        };
        app.present(1);
        app
    }

    fn present(&mut self, milliseconds: u64) {
        let now = self.start + Duration::from_millis(milliseconds);
        RouteOutlet::present_frame_at(&self.outlet, &mut self.runtime, constraints(), now).unwrap();
    }

    fn read(&mut self, label: &str) -> SemanticNodeId {
        let node = find_label(&self.runtime, label).unwrap();
        self.runtime
            .dispatch_semantic_action(node, SemanticAction::DidGainAccessibilityFocus);
        assert_eq!(self.runtime.accessibility_focus().value(), Some(node));
        node
    }

    fn open(&mut self, name: &str, label: &str) {
        self.navigator
            .push(PageRouteBuilder::new(name, item(label)).build());
    }

    /// Reads an item, opens a page over it and starts to close that page.
    fn read_open_and_close(&mut self) -> SemanticNodeId {
        assert!(self.keyboard.has_primary_focus());
        let remembered = self.read("Remembered");
        assert_eq!(self.gains.get(), 1);
        assert!(self.keyboard.has_primary_focus(), "another kind of focus");
        self.open("/dialog", "Dialog");
        self.present(10);
        self.present(400);
        assert!(!self.keyboard.has_primary_focus());
        self.read("Dialog");
        assert!(self.navigator.pop().is_some());
        self.present(500);
        assert!(self.requests.borrow().is_empty(), "the page still leaves");
        remembered
    }

    fn finish_closing(&mut self) {
        self.present(900);
        assert!(find_label(&self.runtime, "Dialog").is_none());
    }

    fn wait(&mut self, milliseconds: u64) {
        std::thread::sleep(Duration::from_millis(milliseconds));
        self.runtime.process_runtime_work();
    }
}

#[test]
fn ios_returns_to_the_item_once_the_page_is_gone() {
    let mut app = App::new(TargetPlatform::Ios, false);
    let remembered = app.read_open_and_close();
    app.finish_closing();
    assert_eq!(*app.requests.borrow(), [Some(remembered)]);
    assert!(app.keyboard.has_primary_focus());
    assert_eq!(app.gains.get(), 1, "the reader tells when it is there");
    app.present(901);
    assert_eq!(app.requests.borrow().len(), 1);
}

#[test]
fn android_waits_300_ms_longer_and_needs_no_frame_for_it() {
    let mut app = App::new(TargetPlatform::Android, false);
    let remembered = app.read_open_and_close();
    app.wait(320);
    assert!(app.requests.borrow().is_empty(), "the page still leaves");
    let gone = Instant::now();
    app.finish_closing();
    assert!(app.requests.borrow().is_empty());
    while app.requests.borrow().is_empty() {
        assert!(gone.elapsed() < Duration::from_secs(5));
        app.wait(5);
    }
    assert!(gone.elapsed() >= Duration::from_millis(300));
    assert_eq!(*app.requests.borrow(), [Some(remembered)]);
}

#[test]
fn only_apps_on_phones_move_the_reader() {
    for (platform, browser) in [
        (TargetPlatform::Windows, false),
        (TargetPlatform::Ios, true),
    ] {
        let mut app = App::new(platform, browser);
        app.read_open_and_close();
        app.finish_closing();
        assert!(app.requests.borrow().is_empty());
    }
}

#[test]
fn a_replaced_page_does_not_return() {
    let mut app = App::new(TargetPlatform::Ios, false);
    app.read("Remembered");
    app.open("/dialog", "Dialog");
    app.present(10);
    app.present(400);
    assert!(
        app.navigator
            .replace(PageRouteBuilder::new("/other", SizedBox::expand()).build())
            .is_some()
    );
    app.present(500);
    app.finish_closing();
    assert!(app.requests.borrow().is_empty());
}

#[test]
fn a_page_that_opens_meanwhile_keeps_the_reader() {
    let mut app = App::new(TargetPlatform::Ios, false);
    app.read_open_and_close();
    app.open("/new", "New");
    app.present(550);
    app.present(950);
    assert!(app.requests.borrow().is_empty());

    let mut app = App::new(TargetPlatform::Android, false);
    app.read_open_and_close();
    app.finish_closing();
    app.open("/new", "New");
    app.present(950);
    app.read("New");
    app.wait(340);
    assert!(app.requests.borrow().is_empty());
}

#[test]
fn a_reader_that_moved_on_by_itself_stays_there() {
    let mut app = App::new(TargetPlatform::Android, false);
    app.read_open_and_close();
    app.finish_closing();
    app.read("Other");
    app.wait(340);
    assert!(app.requests.borrow().is_empty());
}

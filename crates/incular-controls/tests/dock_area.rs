//! A `DockArea` in a running application: windows, pointers and keys.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_accessibility::SemanticActionRequest;
use incular_config::{Constraints, TargetPlatform};
use incular_controls::dock::{
    DockArea, DockController, DockLayout, DockNode, DockSide, DropZone, FloatMode, Pane,
};
use incular_core::{
    InputEvent, Offset, PointerDeviceKind, PointerPhase, Rect, Size,
    input::{Code, Key, KeyboardEvent, Modifiers, NamedKey},
    time::{Duration, Instant},
};
use incular_platform::{
    CapabilitySupport, PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowKind,
    WindowLifecycle, WindowMetrics, WindowObservedState, WindowOptions, WindowPlacement,
};
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_semantics::{Role, SemanticAction, SemanticNode};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Column, Directionality, Expanded, GestureDetector, SingleChildScrollView, SizedBox, Text,
    TextDirection, Widget,
};

const AREA: Size = Size {
    width: 800.,
    height: 600.,
};

struct Desk {
    app: Application,
    main: WindowId,
    dock: DockController<&'static str>,
    now: Instant,
    /// What the app asked the system for each window it opened.
    asked: Vec<WindowOptions>,
}

impl Desk {
    fn new(
        layout: DockLayout<&'static str>,
        mode: FloatMode,
        pane: impl Fn(&&'static str) -> Pane + Clone + 'static,
    ) -> Self {
        Self::page(layout, move |dock| {
            let area = DockArea::new(dock.clone(), pane.clone()).float_mode(mode);
            Directionality::new(TextDirection::Ltr, Widget::from(area)).into()
        })
    }

    /// An application whose page `build` makes around the area.
    fn page(
        layout: DockLayout<&'static str>,
        build: impl Fn(&DockController<&'static str>) -> Widget + 'static,
    ) -> Self {
        let dock = DockController::new(layout);
        let shown = dock.clone();
        let app = Application::new_with_options(WindowOptions::new("Main"), move |_| build(&shown))
            .unwrap();
        let main = app.primary_window();
        let mut desk = Self {
            app,
            main,
            dock,
            now: Instant::now(),
            asked: Vec::new(),
        };
        desk.app
            .handle_window_event(WindowEvent::lifecycle(main, WindowLifecycle::Focused));
        desk.frame();
        desk
    }

    fn frame(&mut self) {
        for _ in 0..3 {
            self.now += Duration::from_millis(16);
            for window in self.app.active_window_ids() {
                self.app
                    .run_window_frame_at(window, Constraints::tight(AREA), self.now)
                    .unwrap();
            }
            for command in self.app.take_native_window_commands() {
                if let NativeWindowCommand::Create { options, .. } = command {
                    self.asked.push(options);
                }
            }
        }
    }

    fn text(&self) -> String {
        self.dock.layout().to_string()
    }

    /// How the panes are grouped, without the sizes.
    fn shape(&self) -> String {
        let text = self.text();
        text.replace(|c: char| c.is_ascii_digit() || c == '.' || c == ' ', "")
    }

    fn windows(&self) -> Vec<WindowId> {
        let mut windows = self.app.active_window_ids();
        windows.retain(|window| *window != self.main);
        windows
    }

    fn nodes(&self, window: WindowId) -> Vec<SemanticNode> {
        let read = |tree: &WidgetTree| {
            tree.semantics()
                .iter()
                .map(|(_, node)| node.clone())
                .collect()
        };
        self.app.window_tree(window, read).unwrap()
    }

    fn find(&self, window: WindowId, role: Role, label: &str) -> SemanticNode {
        let nodes = self.nodes(window);
        let found = nodes
            .iter()
            .find(|node| node.role == role && node.label.as_deref() == Some(label));
        found
            .unwrap_or_else(|| panic!("no {role:?} {label:?} in {nodes:#?}"))
            .clone()
    }

    fn act(&mut self, window: WindowId, node: &SemanticNode, action: SemanticAction) {
        let request = SemanticActionRequest {
            node: node.id,
            action,
        };
        assert!(self.app.dispatch_accessibility_action(window, request));
        self.frame();
    }

    fn pointer(&mut self, phase: PointerPhase, position: Offset) {
        self.app.handle_window_event(WindowEvent::platform(
            self.main,
            PlatformEvent::Input(InputEvent::Pointer { phase, position }),
        ));
        self.frame();
    }

    fn touch(&mut self, phase: PointerPhase, position: Offset) {
        let event = InputEvent::PointerWithMetadata {
            pointer: 7,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons: 1,
            button: None,
            sample: Default::default(),
            phase,
            position,
        };
        self.app.handle_window_event(WindowEvent::platform(
            self.main,
            PlatformEvent::Input(event),
        ));
        self.frame();
    }

    fn press(&mut self, position: Offset) {
        self.pointer(PointerPhase::Down, position);
        self.pointer(PointerPhase::Up, position);
    }

    fn drag(&mut self, from: Offset, to: Offset) {
        self.pointer(PointerPhase::Down, from);
        for step in 1..=5 {
            let part = step as f32 / 5.;
            let way = to - from;
            self.pointer(
                PointerPhase::Move,
                from + Offset::new(way.x * part, way.y * part),
            );
        }
        self.pointer(PointerPhase::Up, to);
    }

    fn key(&mut self, window: WindowId, code: Code, modifiers: Modifiers) {
        for event in [
            KeyboardEvent::key_down(Key::Named(NamedKey::Unidentified), code),
            KeyboardEvent::key_up(Key::Named(NamedKey::Unidentified), code),
        ] {
            let event = InputEvent::Key(KeyboardEvent { modifiers, ..event });
            self.app
                .handle_window_event(WindowEvent::platform(window, PlatformEvent::Input(event)));
            self.frame();
        }
    }
}

fn center(node: &SemanticNode) -> Offset {
    node.bounds.origin + Offset::new(node.bounds.size.width / 2., node.bounds.size.height / 2.)
}

/// The title's part of a tab, which has a button at its end.
fn title(node: &SemanticNode) -> Offset {
    node.bounds.origin + Offset::new(12., 16.)
}

fn corner(rect: Rect) -> Offset {
    rect.origin + Offset::new(rect.size.width, rect.size.height)
}

fn plain(name: &&'static str) -> Pane {
    Pane::new(*name, Text::new(format!("{name} body")))
}

/// `a` beside a group of `b` and `c`.
fn three() -> DockLayout<&'static str> {
    DockLayout::new(DockNode::row([
        DockNode::pane("a"),
        DockNode::tabs(["b", "c"]),
    ]))
}

fn chord() -> Modifiers {
    Modifiers::CONTROL | Modifiers::SHIFT
}

#[test]
fn a_torn_off_pane_gets_a_window_that_docks_it_when_closed() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let main = desk.main;
    let before = desk.text();
    let button = desk.find(main, Role::Button, "Float b");
    desk.press(center(&button));

    let windows = desk.windows();
    assert_eq!(windows.len(), 1);
    let window = windows[0];
    assert_eq!(desk.app.window_kind(window), Some(WindowKind::Satellite));
    assert_eq!(desk.app.window_parent(window), Some(main));
    assert!(desk.dock.layout().is_floating(&"b"));
    desk.find(window, Role::TabPanel, "b");
    assert!(
        desk.nodes(main)
            .iter()
            .all(|node| node.label.as_deref() != Some("b"))
    );

    assert!(desk.app.close_window(window));
    desk.frame();
    assert!(desk.windows().is_empty());
    assert_eq!(desk.text(), before);
}

#[test]
fn the_button_in_a_window_docks_its_pane_and_closes_it() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    desk.dock.float("c");
    desk.frame();
    let window = desk.windows()[0];
    let button = desk.find(window, Role::Button, "Dock c");
    desk.act(window, &button, SemanticAction::Activate);
    assert!(desk.windows().is_empty());
    assert!(!desk.dock.layout().is_floating(&"c"));
}

#[test]
fn a_tab_dragged_out_opens_a_window_there_and_dragged_back_docks() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let main = desk.main;
    let tab = desk.find(main, Role::Tab, "c");
    desk.drag(title(&tab), Offset::new(900., 200.));
    let window = desk.windows()[0];
    let rect = desk.dock.layout().floating()[0].rect;
    assert_eq!(rect.origin, Offset::new(852., 184.));

    // The system tells where the window is, which the layout then reports.
    desk.app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(300, 240), 1.)),
    ));
    desk.app.handle_window_event(WindowEvent::state_changed(
        window,
        WindowObservedState {
            offset_from_parent: Some(Offset::new(820., 100.)),
            client_offset_from_parent: Some(Offset::new(824., 130.)),
            ..WindowObservedState::default()
        },
    ));
    let rect = desk.dock.layout().floating()[0].rect;
    assert_eq!(rect.origin, Offset::new(820., 100.));
    assert_eq!(rect.size, Size::new(300., 240.));

    // Positions stay in the window's own coordinates while it is dragged.
    let tab = title(&desk.find(window, Role::Tab, "c"));
    let target = Offset::new(200., 540.) - Offset::new(824., 130.);
    desk.main = window;
    desk.drag(tab, target);
    desk.main = main;
    assert!(desk.windows().is_empty());
    assert_eq!(desk.shape(), "row(column(tabs(*a),tabs(*c)),tabs(*b))");
}

#[test]
fn a_system_that_places_no_windows_gives_an_ordinary_one() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let mut capabilities = desk.app.window_capabilities(desk.main).unwrap();
    capabilities.display.set_window_position = CapabilitySupport::Unsupported;
    desk.app.set_platform_capabilities(capabilities);
    desk.dock.float("b");
    desk.frame();
    let window = desk.windows()[0];
    assert_eq!(desk.app.window_kind(window), Some(WindowKind::Regular));
    desk.find(window, Role::TabPanel, "b");
    desk.dock.dock_back(&"b");
    desk.frame();
    assert!(desk.windows().is_empty());
}

#[test]
fn an_app_can_keep_floating_panes_in_the_page() {
    floats_in_the_page(Desk::new(three(), FloatMode::InPage, plain));
}

fn floats_in_the_page(mut desk: Desk) {
    let main = desk.main;
    let button = desk.find(main, Role::Button, "Float b");
    desk.press(center(&button));
    assert!(desk.windows().is_empty());
    let usable = Rect::from_origin_size(Offset::new(300., 100.), Size::new(300., 250.));
    desk.dock.dock("b", DropZone::Float(usable)).unwrap();
    desk.frame();
    let place = |desk: &Desk| desk.dock.layout().floating()[0].rect;
    let start = place(&desk);
    let shown = desk.find(main, Role::TabPanel, "b").bounds;
    assert!(start.contains(shown.origin), "{start:?} {shown:?}");

    // Its header moves it, over several moves of the pointer.
    let header = Offset::new(corner(start).x - 60., start.origin.y + 16.);
    desk.drag(header, header + Offset::new(-100., 80.));
    let moved = place(&desk);
    assert_eq!(moved.origin, start.origin + Offset::new(-100., 80.));
    assert_eq!(moved.size, start.size);

    // Its corner resizes it, but not below a usable size.
    let from = corner(moved);
    desk.drag(from, from + Offset::new(-40., -30.));
    let resized = place(&desk);
    assert_eq!(resized.origin, moved.origin);
    assert_eq!(
        resized.size,
        Size::new(moved.size.width - 40., moved.size.height - 30.)
    );
    desk.drag(corner(resized), resized.origin);
    assert!(place(&desk).size.width >= 120.);

    let button = desk.find(main, Role::Button, "Dock b");
    desk.press(center(&button));
    assert!(desk.dock.layout().floating().is_empty());
    assert_eq!(desk.text(), three().to_string());
}

#[test]
fn a_pressed_panel_comes_to_the_front() {
    let mut desk = Desk::new(three(), FloatMode::InPage, plain);
    let at = |x: f32| {
        DropZone::Float(Rect::from_origin_size(
            Offset::new(x, 50.),
            Size::new(300., 200.),
        ))
    };
    desk.dock.dock("a", at(20.)).unwrap();
    desk.dock.dock("b", at(200.)).unwrap();
    desk.frame();
    desk.press(Offset::new(60., 150.));
    let layout = desk.dock.layout();
    assert_eq!(layout.floating().last().unwrap().pane, "a");
}

#[test]
fn never_leaves_no_way_to_tear_off() {
    let mut desk = Desk::new(three(), FloatMode::Never, plain);
    let nodes = desk.nodes(desk.main);
    assert!(
        nodes
            .iter()
            .all(|node| node.label.as_deref() != Some("Float b"))
    );
    let tab = desk.find(desk.main, Role::Tab, "c");
    let before = desk.text();
    desk.drag(title(&tab), Offset::new(900., 200.));
    assert_eq!(desk.text(), before);
}

#[test]
fn content_keeps_its_state_wherever_the_pane_goes_in_the_page() {
    // Counts how often each pane's state starts over.
    let starts = Rc::new(Cell::new(0));
    let taps = Rc::new(RefCell::new(Vec::new()));
    let pane = {
        let (starts, taps) = (starts.clone(), taps.clone());
        move |name: &&'static str| {
            let (starts, taps) = (starts.clone(), taps.clone());
            let content = Widget::from(SizedBox::expand()).observe_retained_mount(move |present| {
                if present {
                    starts.set(starts.get() + 1);
                } else {
                    taps.borrow_mut().push("gone");
                }
            });
            Pane::new(*name, content)
        }
    };
    let mut desk = Desk::new(three(), FloatMode::InPage, pane);
    // The tab behind has not been seen, so its content has not been built.
    assert_eq!(starts.get(), 2);
    desk.dock.activate(&"c");
    desk.frame();
    assert_eq!(starts.get(), 3);
    for zone in [
        DropZone::Beside("a", DockSide::Top),
        DropZone::Edge(DockSide::Right),
        DropZone::TabAt("a", 0),
    ] {
        desk.dock.dock("c", zone).unwrap();
        desk.frame();
        assert_eq!(
            (starts.get(), taps.borrow().len()),
            (3, 0),
            "{}",
            desk.text()
        );
    }
    desk.dock.float("c");
    desk.frame();
    assert_eq!(
        (starts.get(), taps.borrow().len()),
        (3, 0),
        "{}",
        desk.text()
    );
    desk.dock.dock_back(&"c");
    desk.frame();
    assert_eq!(
        (starts.get(), taps.borrow().len()),
        (3, 0),
        "{}",
        desk.text()
    );
    assert!(taps.borrow().is_empty());
    desk.dock.close(&"c");
    desk.frame();
    assert_eq!(taps.borrow().len(), 1);
}

#[test]
fn a_tab_drags_to_a_side_and_escape_stops_it() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let main = desk.main;
    let tab = title(&desk.find(main, Role::Tab, "c"));
    let below = Offset::new(600., 540.);
    let before = desk.text();
    desk.pointer(PointerPhase::Down, tab);
    desk.pointer(PointerPhase::Move, tab + Offset::new(0., 60.));
    desk.pointer(PointerPhase::Move, below);
    desk.key(main, Code::Escape, Modifiers::empty());
    desk.pointer(PointerPhase::Up, below);
    let after = desk.text();
    assert_eq!(after.replace('*', ""), before.replace('*', ""));

    desk.drag(tab, below);
    assert_eq!(desk.shape(), "row(tabs(*a),column(tabs(*b),tabs(*c)))");
}

#[test]
fn a_finger_drags_a_tab_after_a_long_press_and_a_divider_at_once() {
    let mut desk = Desk::new(three(), FloatMode::InPage, plain);
    let main = desk.main;
    let tab = title(&desk.find(main, Role::Tab, "c"));
    let below = Offset::new(600., 540.);
    let before = desk.text();
    for wait in [0, 60] {
        assert_eq!(desk.text(), before);
        desk.touch(PointerPhase::Down, tab);
        for _ in 0..wait {
            desk.frame();
        }
        desk.touch(PointerPhase::Move, tab + Offset::new(20., 200.));
        desk.touch(PointerPhase::Move, below);
        desk.touch(PointerPhase::Up, below);
    }
    assert_eq!(desk.shape(), "row(tabs(*a),column(tabs(*b),tabs(*c)))");

    let label = "Resize the panes left and right of here";
    let from = center(&desk.find(main, Role::Slider, label));
    let to = from + Offset::new(-80., 0.);
    desk.touch(PointerPhase::Down, from);
    desk.touch(PointerPhase::Move, from + Offset::new(-40., 0.));
    desk.touch(PointerPhase::Move, to);
    desk.touch(PointerPhase::Up, to);
    let now = center(&desk.find(main, Role::Slider, label));
    assert!((now.x - to.x).abs() < 1., "{now:?}");
}

#[test]
fn a_divider_drags_and_takes_keys_and_actions() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let main = desk.main;
    let label = "Resize the panes left and right of here";
    let at = |desk: &Desk| center(&desk.find(main, Role::Slider, label));
    let middle = at(&desk);
    desk.drag(middle, middle + Offset::new(100., 0.));
    let dragged = at(&desk);
    assert!((dragged.x - middle.x - 100.).abs() < 1., "{dragged:?}");
    // It stops where the panes behind it have their smallest size.
    desk.drag(dragged, Offset::new(799., 300.));
    let end = at(&desk);
    assert!(end.x < 750., "{end:?}");

    let node = desk.find(main, Role::Slider, label);
    desk.act(main, &node, SemanticAction::Decrement);
    assert!(at(&desk).x < end.x);
    let before = at(&desk);
    let node = desk.find(main, Role::Slider, label);
    desk.act(main, &node, SemanticAction::Focus);
    desk.key(main, Code::ArrowLeft, Modifiers::empty());
    assert!(at(&desk).x < before.x);
    desk.key(main, Code::Enter, Modifiers::empty());
    assert!((at(&desk).x - middle.x).abs() < 1.);
}

#[test]
fn keys_switch_move_float_and_close_tabs() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let main = desk.main;
    let tab = desk.find(main, Role::Tab, "b");
    desk.press(title(&tab));
    let none = Modifiers::empty();
    let steps = [
        (Code::ArrowRight, none, "row(tabs(*a),tabs(b,*c))"),
        (Code::ArrowRight, none, "row(tabs(*a),tabs(*b,c))"),
        (Code::End, none, "row(tabs(*a),tabs(b,*c))"),
        (Code::PageUp, Modifiers::CONTROL, "row(tabs(*a),tabs(*b,c))"),
        (Code::PageDown, chord(), "row(tabs(*a),tabs(c,*b))"),
        (Code::ArrowLeft, chord(), "row(tabs(a,*b),tabs(*c))"),
        (
            Code::ArrowDown,
            chord(),
            "row(column(tabs(*a),tabs(*b)),tabs(*c))",
        ),
        (Code::Delete, none, "row(tabs(*a),tabs(*c))"),
    ];
    for (code, modifiers, expected) in steps {
        desk.key(main, code, modifiers);
        assert_eq!(desk.shape(), expected, "after {code:?}");
        let nodes = desk.nodes(main);
        let focused: Vec<_> = nodes
            .iter()
            .filter(|node| node.role == Role::Tab && node.state.focused)
            .collect();
        assert_eq!(focused.len(), 1, "after {code:?}");
    }

    let tab = desk.find(main, Role::Tab, "c");
    desk.press(title(&tab));
    desk.key(main, Code::Enter, chord());
    let window = desk.windows()[0];
    for (from, to) in [
        (main, WindowLifecycle::Unfocused),
        (window, WindowLifecycle::Focused),
    ] {
        desk.app
            .handle_window_event(WindowEvent::lifecycle(from, to));
    }
    let tab = desk.find(window, Role::Tab, "c");
    desk.main = window;
    desk.press(title(&tab));
    desk.main = main;
    desk.key(window, Code::Enter, chord());
    assert!(desk.windows().is_empty());
    assert_eq!(desk.shape(), "row(tabs(*a),tabs(*c))");
}

#[test]
fn a_pane_can_refuse_to_close_and_its_callback_may_change_the_layout() {
    let asked = Rc::new(Cell::new(0));
    let slot: Rc<RefCell<Option<DockController<&'static str>>>> = Rc::default();
    let pane = {
        let (asked, slot) = (asked.clone(), slot.clone());
        move |name: &&'static str| {
            let (asked, slot) = (asked.clone(), slot.clone());
            plain(name).on_close(move || {
                asked.set(asked.get() + 1);
                let dock = slot.borrow().clone().unwrap();
                dock.activate(&"c");
                asked.get() > 1
            })
        }
    };
    let mut desk = Desk::new(three(), FloatMode::Windows, pane);
    slot.replace(Some(desk.dock.clone()));
    let main = desk.main;
    for open in [true, false] {
        let tab = desk.find(main, Role::Tab, "b");
        desk.act(main, &tab, SemanticAction::Dismiss);
        assert_eq!(desk.dock.is_open(&"b"), open);
    }
    assert_eq!(asked.get(), 2);
    slot.take();
}

#[test]
fn changes_are_told_and_the_area_takes_its_windows_along() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let saved = Rc::new(RefCell::new(Vec::new()));
    let output = saved.clone();
    let subscription = desk
        .dock
        .on_change(move |layout| output.borrow_mut().push(layout.to_string()));
    desk.dock.float("b");
    desk.frame();
    assert_eq!(saved.borrow().len(), 1);
    drop(subscription);
    desk.dock.reset();
    desk.frame();
    assert_eq!(saved.borrow().len(), 1);
    assert!(desk.windows().is_empty());
}

#[test]
fn a_pane_closed_during_its_drag_stays_closed() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let tab = title(&desk.find(desk.main, Role::Tab, "c"));
    desk.pointer(PointerPhase::Down, tab);
    desk.pointer(PointerPhase::Move, tab + Offset::new(0., 60.));
    desk.pointer(PointerPhase::Move, Offset::new(600., 540.));
    desk.dock.close(&"c");
    desk.frame();
    let count = |tree: &WidgetTree| tree.element_count();
    let without = desk.app.window_tree(desk.main, count).unwrap();
    desk.pointer(PointerPhase::Up, Offset::new(600., 540.));
    assert!(!desk.dock.is_open(&"c"));
    // The highlight went with the pane and not with the pointer.
    assert_eq!(desk.app.window_tree(desk.main, count).unwrap(), without);
}

#[test]
fn a_torn_off_window_reopens_where_the_app_puts_it() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let at = |x| Rect::from_origin_size(Offset::new(x, 50.), Size::new(300., 200.));
    desk.dock.dock("c", DropZone::Float(at(900.))).unwrap();
    desk.frame();
    let first = desk.windows();
    assert_eq!(first.len(), 1);
    desk.dock.dock("c", DropZone::Float(at(1200.))).unwrap();
    desk.frame();
    let second = desk.windows();
    assert_eq!(second.len(), 1);
    assert_ne!(first, second);
    assert_eq!(desk.dock.layout().floating()[0].rect, at(1200.));

    let saved = desk.dock.layout().with_floating("d", at(100.));
    desk.dock.set_layout(saved);
    desk.frame();
    assert!(desk.windows().contains(&second[0]), "it did not move");
    assert_eq!(desk.windows().len(), 2);
    desk.dock.reset();
    desk.frame();
    assert!(desk.windows().is_empty());
}

/// The area under a toolbar, as most apps have it.
fn under_a_toolbar(dock: &DockController<&'static str>, mode: FloatMode) -> Widget {
    let area = DockArea::new(dock.clone(), plain).float_mode(mode);
    let column = Column::new([
        Widget::from(SizedBox::new().height(50.)),
        Expanded::new(area).into(),
    ]);
    Directionality::new(TextDirection::Ltr, column).into()
}

/// Tells the app where the system put a window, as a real one does.
fn placed(desk: &mut Desk, window: WindowId, at: Offset) {
    desk.app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(300, 200), 1.)),
    ));
    desk.app.handle_window_event(WindowEvent::state_changed(
        window,
        WindowObservedState {
            offset_from_parent: Some(at),
            client_offset_from_parent: Some(at),
            ..WindowObservedState::default()
        },
    ));
}

#[test]
fn a_saved_window_reopens_in_its_place_below_a_toolbar() {
    let rect = Rect::from_origin_size(Offset::new(900., 40.), Size::new(300., 200.));
    let saved = three().with_floating("d", rect);
    // No pointer has been near the area.
    let mut desk = Desk::page(saved, |dock| under_a_toolbar(dock, FloatMode::Windows));
    let window = desk.windows()[0];
    let asked = desk.asked.last().unwrap().placement.unwrap();
    let below = rect.origin + Offset::new(0., 50.);
    assert_eq!(asked, WindowPlacement::at_point(below));
    placed(&mut desk, window, Offset::new(900., 90.));
    assert_eq!(desk.dock.layout().floating()[0].rect, rect);
}

#[test]
fn a_moved_window_keeps_its_place_when_the_area_or_the_app_goes() {
    let shown = Signal::new(true);
    let visible = shown.clone();
    let mut desk = Desk::page(three(), move |dock| match visible.get() {
        true => under_a_toolbar(dock, FloatMode::Windows),
        false => SizedBox::shrink().into(),
    });
    desk.dock.float("b");
    desk.frame();
    let window = desk.windows()[0];
    placed(&mut desk, window, Offset::new(700., 350.));
    shown.set(false);
    desk.frame();
    assert!(desk.windows().is_empty());
    let moved = Rect::from_origin_size(Offset::new(700., 300.), Size::new(300., 200.));
    assert_eq!(desk.dock.layout().floating()[0].rect, moved);

    // The same controller shows again, and then the application ends.
    shown.set(true);
    desk.frame();
    let window = desk.windows()[0];
    placed(&mut desk, window, Offset::new(20., 150.));
    let main = desk.main;
    assert!(desk.app.close_window(main));
    let moved = Rect::from_origin_size(Offset::new(20., 100.), Size::new(300., 200.));
    assert_eq!(desk.dock.layout().floating()[0].rect, moved);
}

#[test]
fn a_drag_the_system_takes_away_changes_nothing() {
    let mut desk = Desk::new(three(), FloatMode::Windows, plain);
    let before = desk.text();
    let tab = title(&desk.find(desk.main, Role::Tab, "c"));
    let elements = |desk: &Desk| {
        let count = |tree: &WidgetTree| tree.element_count();
        desk.app.window_tree(desk.main, count).unwrap()
    };
    let still = elements(&desk);
    for outside in [Offset::new(600., 540.), Offset::new(900., 200.)] {
        desk.pointer(PointerPhase::Down, tab);
        desk.pointer(PointerPhase::Move, tab + Offset::new(0., 60.));
        desk.pointer(PointerPhase::Move, outside);
        desk.pointer(PointerPhase::Cancel, outside);
        assert_eq!(desk.text(), before);

        desk.touch(PointerPhase::Down, tab);
        for _ in 0..60 {
            desk.frame();
        }
        desk.touch(PointerPhase::Move, tab + Offset::new(20., 200.));
        desk.touch(PointerPhase::Move, outside);
        assert!(elements(&desk) > still, "the tab at the finger");
        desk.touch(PointerPhase::Cancel, outside);
        assert_eq!(elements(&desk), still);
        assert_eq!(desk.text(), before);
    }
    assert!(desk.windows().is_empty());
}

#[test]
fn a_drag_goes_on_when_the_layout_changes_under_it() {
    let mut desk = Desk::new(three(), FloatMode::InPage, plain);
    let tab = title(&desk.find(desk.main, Role::Tab, "c"));
    let below = Offset::new(400., 540.);
    desk.pointer(PointerPhase::Down, tab);
    desk.pointer(PointerPhase::Move, tab + Offset::new(0., 60.));
    desk.dock.close(&"a");
    desk.frame();
    desk.pointer(PointerPhase::Move, below);
    desk.pointer(PointerPhase::Up, below);
    assert_eq!(desk.shape(), "column(tabs(*b),tabs(*c))");
}

#[test]
fn each_controller_has_its_own_content_and_windows() {
    let other = DockController::new(DockLayout::new(DockNode::tabs(["x"])));
    let (second, second_dock) = (Signal::new(false), other.clone());
    let choice = second.clone();
    let built = Rc::new(RefCell::new(Vec::new()));
    let log = built.clone();
    let mut desk = Desk::page(three(), move |dock| {
        let dock = if choice.get() { &second_dock } else { dock };
        let log = log.clone();
        let area = DockArea::new(dock.clone(), move |name: &&'static str| {
            let (log, name) = (log.clone(), *name);
            let body = Widget::from(Text::new(name)).observe_retained_mount(move |present| {
                if present {
                    log.borrow_mut().push(name);
                }
            });
            Pane::new(name, body)
        });
        Directionality::new(TextDirection::Ltr, Widget::from(area)).into()
    });
    desk.dock.float("b");
    desk.frame();
    assert_eq!(desk.windows().len(), 1);
    second.set(true);
    desk.frame();
    assert!(desk.windows().is_empty());
    assert!(built.borrow().contains(&"x"), "{built:?}");
    other.float("x");
    desk.frame();
    assert_eq!(desk.windows().len(), 1);
    second.set(false);
    desk.frame();
    let window = desk.windows();
    assert_eq!(window.len(), 1);
    desk.find(window[0], Role::TabPanel, "b");
}

#[test]
fn an_area_that_is_gone_keeps_nothing_alive() {
    let held = Rc::new(());
    let weak = Rc::downgrade(&held);
    let shown = Signal::new(true);
    let visible = shown.clone();
    let slot = Rc::new(RefCell::new(Some(held)));
    let input = slot.clone();
    let mut desk = Desk::page(three(), move |_| {
        if !visible.get() {
            return SizedBox::shrink().into();
        }
        // The controller lives only here, and its panes hold it.
        let dock = DockController::new(three());
        let (own, held) = (dock.clone(), input.borrow().clone());
        let area = DockArea::new(dock, move |name: &&'static str| {
            let (own, held) = (own.clone(), held.clone());
            plain(name).on_close(move || held.is_some() && own.close(&"a"))
        });
        Directionality::new(TextDirection::Ltr, Widget::from(area)).into()
    });
    slot.take();
    assert!(weak.upgrade().is_some());
    shown.set(false);
    desk.frame();
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_tab_docks_under_the_pointer_in_a_right_to_left_app() {
    let mut desk = Desk::page(three(), |dock| {
        let area = DockArea::new(dock.clone(), plain).float_mode(FloatMode::InPage);
        Directionality::new(TextDirection::Rtl, Widget::from(area)).into()
    });
    let rect = Rect::from_origin_size(Offset::new(300., 100.), Size::new(400., 250.));
    desk.dock.dock("c", DropZone::Float(rect)).unwrap();
    desk.frame();
    let tab = title(&desk.find(desk.main, Role::Tab, "c"));
    desk.drag(tab, Offset::new(200., 540.));
    assert_eq!(desk.shape(), "row(column(tabs(*a),tabs(*c)),tabs(*b))");
}

#[test]
fn a_press_on_a_list_or_a_button_brings_its_panel_forward() {
    let mut desk = Desk::new(three(), FloatMode::InPage, |name| {
        let button = GestureDetector::new(SizedBox::new().width(300.).height(900.)).on_tap(|| {});
        Pane::new(*name, SingleChildScrollView::new(button))
    });
    let at = |x: f32| {
        let size = Size::new(300., 200.);
        DropZone::Float(Rect::from_origin_size(Offset::new(x, 50.), size))
    };
    desk.dock.dock("a", at(20.)).unwrap();
    desk.dock.dock("b", at(200.)).unwrap();
    desk.frame();
    desk.press(Offset::new(60., 150.));
    let layout = desk.dock.layout();
    assert_eq!(layout.floating().last().unwrap().pane, "a");
}

#[test]
fn a_drag_that_resizes_is_one_change() {
    let mut desk = Desk::new(three(), FloatMode::InPage, plain);
    let saved = Rc::new(Cell::new(0));
    let count = saved.clone();
    let _saving = desk.dock.on_change(move |_| count.set(count.get() + 1));
    let label = "Resize the panes left and right of here";
    let middle = center(&desk.find(desk.main, Role::Slider, label));
    let before = desk.text();
    desk.drag(middle, middle + Offset::new(100., 0.));
    assert_ne!(desk.text(), before);
    assert_eq!(saved.get(), 1);

    let rect = Rect::from_origin_size(Offset::new(300., 100.), Size::new(300., 250.));
    desk.dock.dock("b", DropZone::Float(rect)).unwrap();
    desk.frame();
    saved.set(0);
    let header = Offset::new(540., 116.);
    desk.drag(header, header + Offset::new(-100., 80.));
    assert_ne!(desk.dock.layout().floating()[0].rect, rect);
    assert_eq!(saved.get(), 1);
}

#[test]
fn a_panel_resizes_with_keys_and_a_finger() {
    let mut desk = Desk::page(three(), |dock| {
        let area = DockArea::new(dock.clone(), plain);
        Widget::environment_scope(
            TargetPlatform::Android,
            Directionality::new(TextDirection::Ltr, area.float_mode(FloatMode::InPage)).into(),
        )
    });
    let main = desk.main;
    let rect = Rect::from_origin_size(Offset::new(300., 100.), Size::new(300., 250.));
    desk.dock.dock("b", DropZone::Float(rect)).unwrap();
    desk.frame();
    let size = |desk: &Desk| desk.dock.layout().floating()[0].rect.size;
    let tab = desk.find(main, Role::Tab, "b");
    desk.act(main, &tab, SemanticAction::Focus);
    desk.key(main, Code::ArrowRight, Modifiers::SHIFT);
    desk.key(main, Code::ArrowUp, Modifiers::SHIFT);
    let keyed = size(&desk);
    assert!(keyed.width > 300. && keyed.height < 250., "{keyed:?}");

    // A finger lands several pixels from the corner.
    let from = corner(desk.dock.layout().floating()[0].rect) + Offset::new(9., 9.);
    let to = from + Offset::new(60., 40.);
    desk.touch(PointerPhase::Down, from);
    desk.touch(PointerPhase::Move, from + Offset::new(30., 20.));
    desk.touch(PointerPhase::Move, to);
    desk.touch(PointerPhase::Up, to);
    assert!(size(&desk).width > keyed.width + 30., "{:?}", size(&desk));
}

#[test]
fn only_the_latest_closed_panes_keep_their_place() {
    let names: Vec<&'static str> = (0..70)
        .map(|index| &*Box::leak(format!("file {index}").into_boxed_str()))
        .collect();
    let mut layout = DockNode::row([DockNode::pane("a"), DockNode::pane("z")]);
    layout = DockNode::row([layout, DockNode::tabs(names.clone())]);
    let dock = DockController::new(DockLayout::new(layout));
    for name in &names {
        dock.close(name);
    }
    dock.open(names[69]);
    assert!(dock.layout().to_string().contains("file 69"));
    let shape =
        |dock: &DockController<&'static str>| dock.layout().group(&names[0]).unwrap().0.len();
    // The place of the first is forgotten, so it joins the first group.
    dock.open(names[0]);
    assert_eq!(shape(&dock), 2);
    assert!(dock.layout().group(&"a").unwrap().0.contains(&names[0]));
}

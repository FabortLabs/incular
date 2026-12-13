//! Native menu events resolve the active action scope, never an install-time context.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_platform::{WindowEvent, WindowFocusDirection, WindowFocusEvent, WindowOptions};
use incular_runtime::{Application, Runtime};
use incular_widgets::{
    Action, ActionResult, ActionScope, Actions, Column, Focus, FocusNode, Intent, MenuItemId,
    MenuOwnerId, PlatformMenu, PlatformMenuBar, PlatformMenuDelegate, PlatformMenuEvent,
    PlatformMenuItem, PlatformMenuSnapshot, PlatformMenuUpdate, SizedBox, Widget,
};

type MenuHandler = Rc<dyn Fn(PlatformMenuEvent)>;
type Calls = Rc<RefCell<Vec<&'static str>>>;

#[derive(Default)]
struct Backend {
    snapshot: RefCell<Option<PlatformMenuSnapshot>>,
    handler: RefCell<Option<MenuHandler>>,
}

impl PlatformMenuDelegate for Backend {
    fn acquire(&self, _: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }

    fn set_menus(&self, _: MenuOwnerId, snapshot: PlatformMenuSnapshot) -> PlatformMenuUpdate {
        self.snapshot.replace(Some(snapshot));
        PlatformMenuUpdate::Applied
    }

    fn clear_menus(&self, _: MenuOwnerId) -> PlatformMenuUpdate {
        self.snapshot.take();
        PlatformMenuUpdate::Applied
    }

    fn release(&self, _: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }

    fn set_event_handler(
        &self,
        _: MenuOwnerId,
        handler: Option<MenuHandler>,
    ) -> PlatformMenuUpdate {
        self.handler.replace(handler);
        PlatformMenuUpdate::Applied
    }
}

impl Backend {
    fn select(&self, id: &str) {
        let handler = self.handler.borrow().clone().unwrap();
        handler(PlatformMenuEvent::Selected(MenuItemId::new(id)));
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Run;

#[derive(Clone)]
struct Marker(&'static str);

fn scope(label: &'static str, node: FocusNode, calls: &Calls) -> Widget {
    let calls = calls.clone();
    let action = Action::<Run>::with_context(Run, move |intent, context| {
        assert_eq!(intent.command(), &Run);
        assert_eq!(context.unwrap().find::<Marker>().unwrap().0, label);
        calls.borrow_mut().push(label);
        ActionResult::Handled.into()
    });
    let mut actions = Actions::typed();
    actions.register_action(action);
    Widget::environment_scope(
        Marker(label),
        ActionScope::new(
            Rc::new(actions),
            Focus::new(SizedBox::square(20.)).node(node),
        )
        .into(),
    )
}

fn bar(child: Widget, backend: Rc<Backend>) -> Widget {
    let menu = PlatformMenu::with_items(
        "Tools",
        [
            PlatformMenuItem::new("Run")
                .id("run")
                .on_selected_intent(Intent::<Run>::new(Run)),
            PlatformMenuItem::new("Unavailable").id("unavailable"),
            PlatformMenuItem::new("Explicit disable")
                .id("disabled")
                .on_selected_intent(Intent::<Run>::new(Run))
                .disabled(),
        ],
    );
    PlatformMenuBar::with_delegate([menu], child, backend).into()
}

fn constraints() -> Constraints {
    Constraints::tight(Size::new(120., 120.))
}

#[test]
fn native_selection_uses_the_live_focused_context_and_respects_disabled_items() {
    let backend = Rc::new(Backend::default());
    let calls = Calls::default();
    let first = FocusNode::new();
    let second = FocusNode::new();
    let unmapped = FocusNode::new();
    let content = Column::new([
        scope("first", first.clone(), &calls),
        scope("second", second.clone(), &calls),
        Focus::new(SizedBox::square(20.))
            .node(unmapped.clone())
            .into(),
    ]);
    let mut runtime = Runtime::new(bar(content.into(), backend.clone())).unwrap();
    runtime.run_frame(constraints()).unwrap();
    {
        let published = backend.snapshot.borrow();
        let entries = &published.as_ref().unwrap().menus[0].children;
        assert_eq!(
            entries.iter().map(|item| item.enabled).collect::<Vec<_>>(),
            [true, false, false]
        );
    }
    for node in [&first, &second, &unmapped] {
        node.request_focus();
        runtime.run_frame(constraints()).unwrap();
        assert!(node.has_primary_focus());
        backend.select("run");
        backend.select("disabled");
        runtime.process_runtime_work_at(Instant::now());
    }
    assert_eq!(*calls.borrow(), ["first", "second"]);
}

#[test]
fn application_menu_dispatch_follows_native_focus_into_another_live_window() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Wake(AtomicUsize);
    impl incular_runtime::RuntimeWake for Wake {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let backend = Rc::new(Backend::default());
    let calls = Calls::default();
    let first = FocusNode::new();
    let second = FocusNode::new();
    let first_content = bar(scope("first", first.clone(), &calls), backend.clone());
    let mut app = Application::new(move |_| first_content.clone()).unwrap();
    let wake = Arc::new(Wake(AtomicUsize::new(0)));
    app.set_wake_handler(wake.clone());
    let primary = app.primary_window();
    let other = app
        .open_window(
            WindowOptions::default(),
            scope("second", second.clone(), &calls),
        )
        .unwrap()
        .id();
    for (window, node) in [(primary, &first), (other, &second)] {
        app.run_window_frame_at(window, constraints(), Instant::now())
            .unwrap();
        let previous = if window == primary { other } else { primary };
        app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
            window_id: previous,
            focused: false,
            direction: WindowFocusDirection::Undefined,
        }));
        app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
            window_id: window,
            focused: true,
            direction: WindowFocusDirection::Undefined,
        }));
        node.request_focus();
        app.run_window_frame_at(window, constraints(), Instant::now())
            .unwrap();
        assert!(node.has_primary_focus());
        app.process_runtime_work();
        let before = wake.0.load(Ordering::Relaxed);
        backend.select("run");
        assert_eq!(wake.0.load(Ordering::Relaxed), before + 1);
        app.process_runtime_work();
    }
    assert_eq!(*calls.borrow(), ["first", "second"]);

    // Closing the menu owner before the queued selection is delivered must
    // not let an old command invoke an action in the surviving window.
    backend.select("run");
    assert!(app.close_window(primary));
    app.process_runtime_work();
    assert_eq!(*calls.borrow(), ["first", "second"]);
}

#[test]
fn original_intent_menu_publishes_nested_structure_shortcuts_and_enablement() {
    verify_original_structure(true);
}

#[test]
fn original_callback_menu_publishes_the_same_structure() {
    verify_original_structure(false);
}

fn verify_original_structure(intents: bool) {
    use incular_widgets::{
        PlatformMenuEntry, PlatformMenuItemGroup, PlatformMenuShortcut, PlatformMenuSnapshotNode,
        ShortcutModifiers as Modifiers,
    };

    let backend = Rc::new(Backend::default());
    let command = |label: &str, tip, key: Option<(&str, Modifiers)>| {
        let item = PlatformMenuItem::new(label);
        let mut item = if intents {
            item.on_selected_intent(Intent::<Run>::new(Run))
        } else {
            item.on_selected(|| {})
        };
        if let Some(tip) = tip {
            item = item.tooltip(tip);
        }
        if let Some((key, modifier)) = key {
            item = item.shortcut(PlatformMenuShortcut::new(key).modifiers(modifier));
        }
        item
    };
    let group =
        |item: PlatformMenuItem| -> PlatformMenuEntry { PlatformMenuItemGroup::new([item]).into() };
    let deep = PlatformMenu::new(
        "Sub Menu 11",
        [
            group(command(
                "Sub Sub Menu 110",
                None,
                Some(("a", Modifiers::CONTROL)),
            )),
            group(command(
                "Sub Sub Menu 111",
                Some("Sub Sub Menu 111 Tooltip"),
                Some(("b", Modifiers::SHIFT)),
            )),
            command("Sub Sub Menu 112", None, Some(("c", Modifiers::ALT))).into(),
            group(command(
                "Sub Sub Menu 113",
                Some("Sub Sub Menu 113 Tooltip"),
                Some(("d", Modifiers::META)),
            )),
        ],
    );
    let menus = [
        PlatformMenu::with_items(
            "Menu 0",
            [command("Sub Menu 00", Some("Sub Menu 00 Tooltip"), None)],
        )
        .tooltip("Menu 0 Tooltip"),
        PlatformMenu::new(
            "Menu 1",
            [
                group(command("Sub Menu 10", Some("Sub Menu 10 Tooltip"), None)),
                deep.into(),
                command("Sub Menu 12", None, None).into(),
            ],
        ),
        PlatformMenu::with_items("Menu 2", [PlatformMenuItem::new("Sub Menu 20")])
            .tooltip("Menu 2 Tooltip"),
        PlatformMenu::new("Menu 3", []),
    ];
    let _runtime = Runtime::new(
        PlatformMenuBar::with_delegate(menus, SizedBox::shrink(), backend.clone()).into(),
    )
    .unwrap();
    let native = backend.snapshot.borrow();
    let native = native.as_ref().unwrap();
    fn flatten(nodes: &[PlatformMenuSnapshotNode], depth: usize, rows: &mut Vec<String>) {
        for node in nodes {
            if node.separator {
                rows.push(format!("{depth}|"));
                continue;
            }
            let shortcut = node.shortcut.as_ref().map_or(String::new(), |key| {
                format!("{}:{:?}", key.key, key.modifiers)
            });
            rows.push(format!(
                "{depth}|{}|{}|{}|{shortcut}",
                node.label,
                u8::from(node.enabled),
                node.tooltip.as_deref().unwrap_or(""),
            ));
            flatten(&node.children, depth + 1, rows);
        }
    }
    let mut rows = Vec::new();
    flatten(&native.menus, 0, &mut rows);
    assert_eq!(
        rows,
        [
            "0|Menu 0|1|Menu 0 Tooltip|",
            "1|Sub Menu 00|1|Sub Menu 00 Tooltip|",
            "0|Menu 1|1||",
            "1|Sub Menu 10|1|Sub Menu 10 Tooltip|",
            "1|",
            "1|Sub Menu 11|1||",
            "2|Sub Sub Menu 110|1||a:ShortcutModifiers(CONTROL)",
            "2|",
            "2|Sub Sub Menu 111|1|Sub Sub Menu 111 Tooltip|b:ShortcutModifiers(SHIFT)",
            "2|",
            "2|Sub Sub Menu 112|1||c:ShortcutModifiers(ALT)",
            "2|",
            "2|Sub Sub Menu 113|1|Sub Sub Menu 113 Tooltip|d:ShortcutModifiers(META)",
            "1|Sub Menu 12|1||",
            "0|Menu 2|1|Menu 2 Tooltip|",
            "1|Sub Menu 20|0||",
            "0|Menu 3|0||",
        ]
    );
}

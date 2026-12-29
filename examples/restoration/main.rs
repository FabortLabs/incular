//! Opt-in, declarative session restoration. Close and relaunch to see the
//! counter, the text with its selection, the scroll offset, the routes and
//! the inspector window come back, without serializing the widget tree.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::widgets::internal::{ScrollView, TextEditingController};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};
use ui::{BLUE, TEAL, TONES, Ui};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const NOTES: [(&str, &str); 6] = [
    ("Call the printer", "Monday"),
    ("Send the invoice", "Monday"),
    ("Pick up the bikes", "Tuesday"),
    ("Water the plants", "Wednesday"),
    ("Book the train", "Thursday"),
    ("Return the books", "Friday"),
];

fn key(value: &str) -> RestorationKey {
    RestorationKey::new(value).expect("example restoration keys are stable")
}

/// Everything the main window restores, created on its first build.
#[derive(Clone)]
struct MainState {
    count: Restorable<u32>,
    editor: TextEditingController,
    editor_focus: FocusNode,
    scroll: ScrollController,
    navigator: Navigator,
    navigation: Restorable<NavigatorSnapshot>,
    restoration: RestorationHandle,
}

impl MainState {
    fn restore(cx: &mut BuildContext, registry: &RouteRegistry, home: &RestorableRouteId) -> Self {
        const ENABLED: &str = "restoration is enabled for this example";
        let scope = cx.restoration_scope().expect(ENABLED);
        let count = cx.restored_signal(key("counter"), 0_u32).expect(ENABLED);
        let editor =
            TextEditingController::with_text("This text and its selection survive a relaunch.");
        editor.bind_restoration(scope.child_unchecked(key("editor")), key("document"));
        let scroll = ScrollController::restored(scope.child_unchecked(key("scroll")), key("items"));
        let navigation = cx
            .restorable(key("navigation"), NavigatorSnapshot::default())
            .expect(ENABLED);
        let navigator = Navigator::new();
        let report = registry.restore_navigator(&navigator, &navigation.get());
        if report.restored_routes == 0 {
            registry
                .navigate_restorable(&navigator, RestorableRoute::new(home.clone(), json!({})))
                .expect("registered home route");
            // Seed the snapshot after this build has returned: signals must not
            // be written while building.
            let snapshot = navigator.restoration_snapshot();
            let navigation = navigation.clone();
            cx.spawn_into(async {}, move |_, _| {
                let _ = navigation.set(snapshot);
            });
        }
        Self {
            count,
            editor,
            editor_focus: FocusNode::new(),
            scroll,
            navigator,
            navigation,
            restoration: cx.restoration().expect(ENABLED),
        }
    }
}

/// The page of a route: a colored panel with the name of the route.
fn route_page(title: &str, note: &str, color: Color) -> Page {
    let line =
        |text: &str, size, weight| Text::new(text).style(ui::style(size, weight, Color::WHITE));
    let panel = Container::new()
        .padding(EdgeInsets::all(20.0))
        .decoration(
            BoxDecoration::new()
                .color(color)
                .border_radius(BorderRadius::circular(10.0)),
        )
        .child(
            Column::new([
                line(title, 18.0, FontWeight::W600),
                line(note, 13.0, FontWeight::W400),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(2.0),
        );
    Page::new(title, SizedBox::new().width(f32::INFINITY).child(panel))
}

fn inspector_options() -> WindowOptions {
    WindowOptions {
        title: "Restoration Inspector".into(),
        initial_logical_size: Size::new(460.0, 360.0),
        ..WindowOptions::default()
    }
}

fn increment(count: &Restorable<u32>) -> impl Fn() + 'static {
    let count = count.clone();
    move || count.update(|value| *value += 1)
}

/// The second window: it shows the shared count and keeps one of its own.
fn inspector(shared: Restorable<u32>) -> impl Fn(&mut BuildContext) -> Widget + 'static {
    let own = RefCell::new(None::<Restorable<u32>>);
    move |cx| {
        let own = own
            .borrow_mut()
            .get_or_insert_with(|| {
                cx.restored_signal(key("inspector-count"), 0_u32)
                    .expect("restoration is enabled for this example")
            })
            .clone();
        let ui = Ui::new(cx);
        ui.app(SingleChildScrollView::new(Padding::all(
            24.0,
            ui.stack([
                ui.title("Restorable inspector").into(),
                ui.muted("Leave this window open and it returns with the next launch.")
                    .into(),
                ui.fact("Shared counter", shared.get().to_string()),
                ui.fact("Counter of this window", own.get().to_string()),
                ui.flow([
                    FilledButton::new("Increment shared counter")
                        .on_click(increment(&shared))
                        .into(),
                    OutlinedButton::new("Increment inspector state")
                        .on_click(increment(&own))
                        .into(),
                ]),
            ]),
        )))
    }
}

fn main() {
    let registry = RouteRegistry::new();
    let home = registry
        .register_restorable("/home", |_| {
            Ok(route_page("Home", "The first route.", BLUE))
        })
        .expect("unique example route");
    let details = registry
        .register_restorable("/details", |_| {
            Ok(route_page(
                "Details",
                "Pushed on top, and restored there.",
                TEAL,
            ))
        })
        .expect("unique example route");

    let state = Rc::new(RefCell::new(None::<MainState>));
    let state_for_build = state.clone();
    let config = RestorationConfig::file_backed("dev.incular.examples.restoration", 1)
        .expect("a platform application-state directory");
    let mut app = Application::new_restorable(
        WindowRestorationId::new("main").expect("stable main window ID"),
        "main",
        WindowOptions {
            title: "Incular Restoration".into(),
            initial_logical_size: Size::new(860.0, 760.0),
            ..WindowOptions::default()
        },
        config,
        move |cx| {
            let state = state_for_build
                .borrow_mut()
                .get_or_insert_with(|| MainState::restore(cx, &registry, &home))
                .clone();
            let ui = Ui::new(cx);
            let opener = cx
                .window_opener()
                .expect("application owns a window opener");
            ui.page(
                "State restoration",
                "Change something, close the window and start the app again.",
                [
                    ui.pair(
                        counter(&ui, &state, opener),
                        routes(&ui, &state, &registry, &details),
                    ),
                    ui.pair(document(&ui, &state), notes(&ui, &state)),
                    snapshot(&ui, &state),
                ],
            )
        },
    )
    .expect("valid restoration application");

    let count = state
        .borrow()
        .as_ref()
        .expect("main window mounts before restoration factories run")
        .count
        .clone();
    app.register_restorable_window_factory("inspector", inspector_options(), inspector(count))
        .expect("valid inspector factory");
    let restored = app
        .restore_restorable_windows()
        .expect("valid restored inspector descriptor");
    if let Some(path) = app.restoration_path() {
        eprintln!("Restoration snapshot: {}", path.display());
    }
    eprintln!("Restored {restored} auxiliary window(s) before first presentation.");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native restoration application");
}

fn counter(ui: &Ui, state: &MainState, opener: WindowOpener) -> Widget {
    let count = state.count.clone();
    let open = move || {
        let _ = opener.open_restorable_window_with(
            WindowRestorationId::new("inspector").expect("stable inspector window ID"),
            "inspector",
            inspector_options(),
            inspector(count.clone()),
        );
    };
    ui.section(
        "Counter and windows",
        "A signal and an open window.",
        ui.stack([
            ui.fact("Counter", state.count.get().to_string()),
            ui.flow([
                FilledButton::new("Increment persistent counter")
                    .on_click(increment(&state.count))
                    .into(),
                OutlinedButton::new("Open restorable inspector")
                    .on_click(open)
                    .into(),
            ]),
        ]),
    )
}

fn routes(
    ui: &Ui,
    state: &MainState,
    registry: &RouteRegistry,
    details: &RestorableRouteId,
) -> Widget {
    let current = state
        .navigator
        .current()
        .expect("home route is always present");
    let push = {
        let (registry, details) = (registry.clone(), details.clone());
        let (navigator, navigation) = (state.navigator.clone(), state.navigation.clone());
        move || {
            let arguments = json!({ "source": "restoration example" });
            let route = RestorableRoute::new(details.clone(), arguments);
            if registry.navigate_restorable(&navigator, route).is_ok() {
                let _ = navigation.set(navigator.restoration_snapshot());
            }
        }
    };
    let pop = {
        let (navigator, navigation) = (state.navigator.clone(), state.navigation.clone());
        move || {
            if navigator.can_pop() {
                let _ = navigator.pop();
                let _ = navigation.set(navigator.restoration_snapshot());
            }
        }
    };
    ui.section(
        "Routes",
        "The stack of the navigator, with its arguments.",
        ui.stack([
            current.presented_child(),
            ui.fact(
                "Routes on the stack",
                state.navigator.routes().len().to_string(),
            ),
            ui.flow([
                FilledButton::new("Push restorable details")
                    .on_click(push)
                    .into(),
                OutlinedButton::new("Pop route").on_click(pop).into(),
            ]),
        ]),
    )
}

fn document(ui: &Ui, state: &MainState) -> Widget {
    ui.section(
        "Text",
        "The committed text and the selection.",
        ui.field(&state.editor, &state.editor_focus)
            .multiline(true)
            .placeholder("Persistent text")
            .size(Size::new(0.0, 176.0)),
    )
}

fn notes(ui: &Ui, state: &MainState) -> Widget {
    let rows = (0..48_usize).map(|index| {
        let (title, day) = NOTES[index % NOTES.len()];
        let dot = Container::new().width(8.0).height(8.0).decoration(
            BoxDecoration::new()
                .color(TONES[index % TONES.len()])
                .border_radius(BorderRadius::circular(4.0)),
        );
        Padding::symmetric(
            0.0,
            7.0,
            Row::new([
                dot.into(),
                Expanded::new(ui.body(title)).into(),
                Widget::from(ui.muted(day)),
            ])
            .spacing(12.0),
        )
    });
    ui.section(
        "Scroll offset",
        "The list opens where you left it.",
        SizedBox::new().height(182.0).child(ScrollView::vertical(
            state.scroll.clone(),
            Column::new(rows),
        )),
    )
}

fn snapshot(ui: &Ui, state: &MainState) -> Widget {
    let path = state
        .restoration
        .path()
        .map_or_else(|| "In memory".to_owned(), |path| path.display().to_string());
    let (reset, flush) = (state.restoration.clone(), state.restoration.clone());
    ui.section(
        "Snapshot",
        "Written a moment after each change, and when the app closes.",
        ui.stack([
            ui.muted(path).into(),
            ui.flow([
                OutlinedButton::new("Flush snapshot")
                    .on_click(move || flush.flush())
                    .into(),
                OutlinedButton::new("Reset restoration for next launch")
                    .on_click(move || reset.reset())
                    .into(),
            ]),
        ]),
    )
}

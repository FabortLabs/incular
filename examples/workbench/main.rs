//! What an ordinary application needs, on one page and from the base widgets
//! alone, without Controls or Material: signals, a Tokio task, commands and
//! focus, retained editing with undo, form validation, routes, virtualized
//! lists, slivers, images and compositor transitions, and locales.

use incular::prelude::*;
use incular::time::Instant;
use plain::{Plain, style};
use std::{cell::Cell, rc::Rc, time::Duration};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "../ui/plain.rs"]
mod plain;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const EMBEDDED_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0,
    0, 0, 114, 182, 13, 36, 0, 0, 0, 24, 73, 68, 65, 84, 120, 156, 5, 193, 129, 1, 0, 0, 4, 192,
    160, 248, 220, 229, 83, 34, 105, 71, 226, 30, 63, 110, 6, 127, 180, 47, 0, 167, 0, 0, 0, 0, 73,
    69, 78, 68, 174, 66, 96, 130,
];
const ROWS: usize = 100_000;

/// A catalog of one message, enough for typed locales and their fallback.
#[derive(Clone, Copy)]
struct Catalog;

impl LocalizationCatalog for Catalog {
    fn supported_locales(&self) -> &[Locale] {
        static LOCALES: std::sync::OnceLock<[Locale; 2]> = std::sync::OnceLock::new();
        LOCALES.get_or_init(|| [locale("en"), locale("fr")])
    }

    fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
        match (locale.id.language.as_str(), key) {
            ("fr", "greeting") => Some("Bonjour"),
            (_, "greeting") => Some("Hello"),
            _ => None,
        }
    }
}

fn locale(tag: &str) -> Locale {
    tag.parse().expect("valid locale")
}

/// The state of the page. It lives outside the builder, which runs again when
/// a signal it read changes.
struct Workbench {
    count: Signal<u32>,
    saves: Signal<u32>,
    sync: Signal<AsyncState<String, String>>,
    started: Cell<bool>,
    navigator: Navigator,
    routes: Signal<u64>,
    locale: Signal<Locale>,
    draft: TextEditingController,
    undo: UndoHistoryController,
    form: FormController,
    name: TextEditingController,
    name_field: FormField,
    focus: FocusScopeNode,
    first: FocusNode,
    second: FocusNode,
    actions: Rc<Actions<Command>>,
    shortcuts: Rc<Shortcuts<Command>>,
    image: ImageHandle,
}

impl Workbench {
    fn new() -> Self {
        let navigator = Navigator::new();
        navigator.push(Route::new("Home", route_page("Home")));

        let draft = TextEditingController::with_text("Meet at the harbor at nine.");
        let form = FormController::new();
        let name = TextEditingController::with_text("Harbor walk");
        let name_field = form
            .register(name.clone())
            .validator(|value| value.trim().is_empty().then(|| "Enter a name".to_owned()));

        let focus = FocusScopeNode::new();
        let (first, second) = (FocusNode::new(), FocusNode::new());
        focus.register(&first);
        focus.register(&second);

        let saves = Signal::new(0_u32);
        let mut actions = Actions::<Command>::typed();
        let mut shortcuts = Shortcuts::<Command>::typed();
        actions.register(Command::new("save"), {
            let saves = saves.clone();
            move || saves.update(|count| *count += 1)
        });
        shortcuts.bind(
            ShortcutKey::new(Code::KeyS, Modifiers::CONTROL),
            Command::new("save"),
        );

        Self {
            count: Signal::new(0),
            saves,
            sync: Signal::new(AsyncState::Loading),
            started: Cell::new(false),
            navigator,
            routes: Signal::new(0),
            locale: Signal::new(locale("en")),
            undo: UndoHistoryController::new(draft.clone()),
            draft,
            form,
            name,
            name_field,
            focus,
            first,
            second,
            actions: Rc::new(actions),
            shortcuts: Rc::new(shortcuts),
            image: ImageHandle::embedded(EMBEDDED_PNG).expect("embedded reference image"),
        }
    }

    /// Restores the draft and starts the task, once, in the first build.
    fn start(&self, cx: &mut BuildContext) {
        if self.started.replace(true) {
            return;
        }
        if let Some(scope) = cx.restoration_scope()
            && let Ok(key) = RestorationKey::new("workbench-editor")
        {
            self.draft.bind_restoration(scope, key);
        }
        let sync = self.sync.clone();
        cx.spawn_into(
            async {
                incular::runtime::sleep(Duration::from_millis(500)).await;
                "Up to date".to_owned()
            },
            move |result, _| {
                sync.set(match result {
                    Ok(value) => AsyncState::Ready(value),
                    Err(error) => AsyncState::Error(format!("{error:?}")),
                });
            },
        );
    }

    fn build(&self, cx: &mut BuildContext) -> Widget {
        self.start(cx);
        let look = Plain::new(cx);
        let left = [
            self.state(look),
            self.commands(look),
            self.editing(look),
            self.form(look),
            self.environment(look, cx),
        ];
        let right = [
            self.routes(look),
            list(look),
            slivers(look),
            self.pictures(look),
        ];
        let cards = if cx.viewport().width < 760.0 {
            column(left.into_iter().chain(right))
        } else {
            Row::new([
                Widget::from(Expanded::new(column(left))),
                Expanded::new(column(right)).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(16.0)
            .into()
        };
        let page = column([
            look.heading("Workbench").into(),
            look.note("Everything an application needs, from the base widgets alone.")
                .into(),
            SizedBox::new().height(8.0).into(),
            cards,
        ]);
        look.app(SingleChildScrollView::new(Align::new(
            Alignment::TOP_CENTER,
            ConstrainedBox::new(
                Constraints::new(0.0, 1040.0, 0.0, f32::INFINITY),
                Padding::new(look.margins(), page),
            ),
        )))
    }

    fn state(&self, look: Plain) -> Widget {
        let sync = match self.sync.get() {
            AsyncState::Idle => "Idle".to_owned(),
            AsyncState::Loading => "Loading…".to_owned(),
            AsyncState::Ready(value) => value,
            AsyncState::Error(error) => format!("Failed: {error}"),
        };
        let count = self.count.clone();
        look.section(
            "State",
            "A signal, and a Tokio task that answers after half a second.",
            stack([
                fact(look, "Counter", self.count.get().to_string()),
                fact(look, "Sync", sync),
                actions([action(look, "Increment", true, move || {
                    count.update(|value| *value += 1);
                })]),
            ]),
        )
    }

    fn commands(&self, look: Plain) -> Widget {
        // Reading the focus here rebuilds the page when it moves.
        let target = |label: &str, node: &FocusNode| {
            let line = if node.has_focus() {
                look.accent
            } else {
                look.line
            };
            Widget::from(Expanded::new(
                KeyboardListener::new(
                    Container::new()
                        .padding(EdgeInsets::symmetric(12.0, 10.0))
                        .decoration(
                            BoxDecoration::new()
                                .color(look.canvas)
                                .border(Border::new(1.0, line))
                                .border_radius(BorderRadius::circular(8.0)),
                        )
                        .child(look.body(label)),
                )
                .focus_node(node.clone())
                .with_shortcuts(self.shortcuts.clone(), self.actions.clone()),
            ))
        };
        let focus_first = {
            let (scope, node) = (self.focus.clone(), self.first.clone());
            move || {
                let _ = scope.request_focus(&node);
            }
        };
        let focus_next = {
            let scope = self.focus.clone();
            move || {
                let _ = scope.focus_next(false);
            }
        };
        let save = {
            let (shortcuts, actions) = (self.shortcuts.clone(), self.actions.clone());
            move || {
                let mut event =
                    KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyS);
                event.modifiers = Modifiers::CONTROL;
                let _ = shortcuts.handle_actions(event, &actions);
            }
        };
        look.section(
            "Commands and focus",
            "Ctrl+S saves while one of the two has the focus.",
            stack([
                Row::new([
                    target("Sidebar", &self.first),
                    target("Canvas", &self.second),
                ])
                .spacing(8.0)
                .into(),
                fact(look, "Saved", format!("{} times", self.saves.get())),
                actions([
                    action(look, "Focus first", false, focus_first),
                    action(look, "Focus next", false, focus_next),
                    action(look, "Simulate Ctrl+S", false, save),
                ]),
            ]),
        )
    }

    fn editing(&self, look: Plain) -> Widget {
        let history = self.undo.status();
        let (undo, redo) = (self.undo.clone(), self.undo.clone());
        let yes_no = |value| if value { "Yes" } else { "No" };
        look.section(
            "Editing",
            "Input methods, whole graphemes and undo.",
            stack([
                editor(look, &self.draft, "Write a note"),
                fact(look, "Can undo", yes_no(history.can_undo)),
                fact(look, "Can redo", yes_no(history.can_redo)),
                actions([
                    action(look, "Undo", false, move || {
                        let _ = undo.undo();
                    }),
                    action(look, "Redo", false, move || {
                        let _ = redo.redo();
                    }),
                ]),
            ]),
        )
    }

    fn form(&self, look: Plain) -> Widget {
        let valid = self.form.validate();
        let error = self.name_field.error().filter(|_| !valid);
        let (validate, reset) = (self.form.clone(), self.form.clone());
        look.section(
            "Form",
            "The name must not be empty.",
            stack([
                editor(look, &self.name, "Name of the trip"),
                fact(look, "Status", error.unwrap_or_else(|| "Valid".to_owned())),
                actions([
                    action(look, "Validate", true, move || {
                        let _ = validate.validate();
                    }),
                    action(look, "Reset", false, move || reset.reset()),
                ]),
            ]),
        )
    }

    fn routes(&self, look: Plain) -> Widget {
        // The navigator is not a signal; this counter rebuilds after a change.
        self.routes.get();
        let route = self.navigator.current().expect("home route");
        let navigate = |label, primary, change: fn(&Navigator)| {
            let (navigator, routes) = (self.navigator.clone(), self.routes.clone());
            action(look, label, primary, move || {
                change(&navigator);
                routes.update(|count| *count += 1);
            })
        };
        look.section(
            "Routes",
            "A stack of pages with typed transitions.",
            stack([
                route.presented_child(),
                fact(look, "Active route", route.name.to_string()),
                actions([
                    navigate("Push route", true, |navigator| {
                        let fade =
                            RouteTransition::fade_in(Duration::from_millis(220), Instant::now());
                        navigator
                            .push(Route::new("Details", route_page("Details")).transition(fade));
                    }),
                    navigate("Modal route", false, |navigator| {
                        navigator.push(Route::new("Modal", route_page("Modal")).dialog());
                    }),
                    navigate("Popup route", false, |navigator| {
                        navigator.push(Route::new("Popup", route_page("Popup")).popup(None));
                    }),
                    navigate("Pop route", false, |navigator| {
                        if navigator.can_pop() {
                            let _ = navigator.pop();
                        }
                    }),
                ]),
            ]),
        )
    }

    fn pictures(&self, look: Plain) -> Widget {
        let image = Semantics::new(ClipRRect::new(
            8.0,
            Image::new(self.image.clone())
                .width(64.0)
                .height(64.0)
                .fit(BoxFit::Fill),
        ))
        .label("Reference image");
        let check = IconData::new('✓' as u32).font_family("System UI");
        let glyph = Text::new(check.glyph_text().unwrap_or_default().to_string()).style(style(
            32.0,
            FontWeight::W600,
            look.accent,
        ));
        let square = |opacity| {
            Opacity::new(
                opacity,
                Container::new().width(40.0).height(40.0).decoration(
                    BoxDecoration::new()
                        .color(look.accent)
                        .border_radius(BorderRadius::circular(8.0)),
                ),
            )
        };
        look.section(
            "Pictures and transforms",
            "An image, an icon glyph, a turned square and a faded one.",
            Wrap::new([
                Widget::from(image),
                glyph.into(),
                Padding::all(8.0, RotationTransition::from_turns(0.125, square(1.0))).into(),
                square(0.4).into(),
            ])
            .spacing(20.0)
            .cross_axis_alignment(WrapCrossAlignment::Center),
        )
    }

    fn environment(&self, look: Plain, cx: &BuildContext) -> Widget {
        let viewport = cx.viewport();
        let locale_now = self.locale.get();
        let greeting = Localizations::new(
            locale_now.clone(),
            Catalog,
            Builder::new(move |cx| {
                let message = Localizations::maybe_text_of(cx, "greeting").unwrap_or_default();
                look.title(message).into()
            }),
        );
        let speak = |label, tag: &'static str| {
            let current = self.locale.clone();
            action(look, label, false, move || {
                current.set(locale(tag));
            })
        };
        look.section(
            "Environment",
            "What the window tells the page, and the language it chose.",
            stack([
                greeting.into(),
                fact(look, "Locale", locale_now.to_string()),
                fact(
                    look,
                    "Window",
                    format!("{:.0} × {:.0}", viewport.width, viewport.height),
                ),
                fact(look, "Scale", format!("{:.2}", cx.scale_factor())),
                fact(look, "Brightness", format!("{:?}", cx.brightness())),
                actions([speak("English", "en"), speak("French", "fr")]),
            ]),
        )
    }
}

fn main() {
    let workbench = Workbench::new();
    let mut options = WindowOptions::new("Incular Workbench");
    options.initial_logical_size = Size::new(1080.0, 820.0);
    let app = Application::new_with_options(options, move |cx| workbench.build(cx))
        .expect("valid workbench application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native workbench application");
}

fn list(look: Plain) -> Widget {
    look.section(
        "Virtualized list",
        "100,000 orders, of which only the visible ones are built.",
        SizedBox::new()
            .height(200.0)
            .child(ListView::builder(ROWS, move |index| {
                let state = ["Packed", "Sent", "Delivered"][index % 3];
                row(look, format!("Order {:06}", index + 1), state)
            })),
    )
}

fn slivers(look: Plain) -> Widget {
    let header = Container::new()
        .color(look.surface)
        .padding(EdgeInsets::symmetric(0.0, 6.0))
        .child(look.title("Stops"));
    let stops = CustomScrollView::new(vec![
        Box::new(PinnedHeaderSliver::new(header)) as Box<dyn Sliver>,
        Box::new(SliverFixedExtentList::new(40, 32.0, move |index| {
            row(look, format!("Stop {}", index + 1), "10 min")
        })),
    ])
    .physics(ScrollPhysics::clamping().bouncing().always_scrollable());
    let pages = PageView::builder(3, move |index| {
        let (title, note) = [
            ("Morning", "Along the pier to the lighthouse"),
            ("Noon", "Lunch at the market hall"),
            ("Evening", "Back over the bridge"),
        ][index];
        Container::new()
            .padding(EdgeInsets::symmetric(16.0, 12.0))
            .decoration(
                BoxDecoration::new()
                    .color(look.fill)
                    .border_radius(BorderRadius::circular(10.0)),
            )
            .child(
                Column::new([look.title(title), look.note(note)])
                    .cross_axis_alignment(CrossAxisAlignment::Start),
            )
    });
    // The page scrolls, so it gives viewports no height of their own.
    look.section(
        "Slivers and pages",
        "A header that stays, and three pages to swipe.",
        stack([
            SizedBox::new().height(160.0).child(stops).into(),
            SizedBox::new().height(72.0).child(pages).into(),
        ]),
    )
}

/// The colored panel that stands for a page.
fn route_page(title: &str) -> Widget {
    let line = |text: &str, size, weight| Text::new(text).style(style(size, weight, Color::WHITE));
    Container::new()
        .padding(EdgeInsets::all(16.0))
        .decoration(
            BoxDecoration::new()
                .color(Color::rgba(43, 98, 227, 255))
                .border_radius(BorderRadius::circular(10.0)),
        )
        .child(
            Column::new([
                line(title, 16.0, FontWeight::W600),
                line("The page of this route", 13.0, FontWeight::W400),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start),
        )
        .into()
}

/// A button that a pointer, a finger and a screen reader can press.
fn action(look: Plain, label: &str, primary: bool, on_tap: impl Fn() + 'static) -> Widget {
    let on_tap = Rc::new(on_tap);
    let tap = on_tap.clone();
    let face = GestureDetector::new(look.button_face(label, primary))
        .on_tap(move || tap())
        .motion(|m| {
            m.hovered(|pose| pose.brightness(0.95))
                .pressed(|pose| pose.scale(0.97))
        });
    Semantics::new(face)
        .button(true)
        .label(label)
        .enabled(true)
        .on_tap(move || on_tap())
        .into()
}

fn editor(look: Plain, controller: &TextEditingController, placeholder: &str) -> Widget {
    let field = EditableText::new(controller.clone())
        .size(Size::new(0.0, 40.0))
        .content_padding(EdgeInsets::symmetric(12.0, 8.0))
        .center_single_line_vertically(true)
        .style(style(14.0, FontWeight::W400, look.ink))
        .cursor_color(look.accent)
        .placeholder(placeholder)
        .placeholder_color(look.muted)
        .focused_border(Border::new(1.0, look.accent), 8.0);
    Container::new()
        .decoration(
            BoxDecoration::new()
                .color(look.canvas)
                .border(Border::new(1.0, look.line))
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(field)
        .into()
}

fn row(look: Plain, title: String, note: &str) -> Widget {
    SizedBox::new()
        .height(32.0)
        .child(Row::new([
            Widget::from(Expanded::new(look.body(title))),
            look.note(note).into(),
        ]))
        .into()
}

fn fact(look: Plain, label: &str, value: impl Into<String>) -> Widget {
    Row::new([
        Widget::from(Expanded::new(look.note(label))),
        look.body(value).into(),
    ])
    .into()
}

fn actions(buttons: impl IntoIterator<Item = Widget>) -> Widget {
    Wrap::new(buttons).spacing(8.0).run_spacing(8.0).into()
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Widget {
    list_of(children, 10.0)
}

fn column(children: impl IntoIterator<Item = Widget>) -> Widget {
    list_of(children, 16.0)
}

fn list_of(children: impl IntoIterator<Item = Widget>, spacing: f32) -> Widget {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(spacing)
        .into()
}

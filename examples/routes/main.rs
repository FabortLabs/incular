//! Pages with typed routes: an enum holds the paths, and links, Back and the
//! browser's address bar lead to its variants.

use incular::material::{FilledButton, OutlinedButton, Theme};
use incular::prelude::*;
use incular::widgets::BuildContext as PageContext;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// `cargo incular run -p incular-routes-example`, or in a browser, where
/// `#/notes/2` after the page's address opens the second note.
#[derive(Clone, Debug, PartialEq, Routes)]
enum AppRoute {
    #[route("/")]
    Home,
    #[route("/notes?{sort}")]
    Notes { sort: Option<Sort> },
    #[route("/notes/{id}")]
    Note { id: usize },
    #[route("/favorite")]
    PickFavorite,
    #[route("/{..path}")]
    NotFound { path: String },
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, RouteParam)]
enum Sort {
    NewestFirst,
    OldestFirst,
}

const NOTES: [(&str, &str); 3] = [
    ("Groceries", "Oats, lemons and coffee."),
    ("Travel", "The train leaves at 7:15 from platform 4."),
    ("Books", "Return two by the end of the month."),
];

fn main() {
    let favorite = Signal::new(None);
    let router = AppRouter::new(AppRoute::Home, move |route, cx| page(route, &favorite, cx)).shell(
        [
            (Tab::Home, AppRoute::Home),
            (Tab::Notes, AppRoute::Notes { sort: None }),
        ],
        |route| match route {
            AppRoute::Home | AppRoute::PickFavorite | AppRoute::NotFound { .. } => Some(Tab::Home),
            AppRoute::Notes { .. } | AppRoute::Note { .. } => Some(Tab::Notes),
        },
        side_bar,
    );
    let mut options = WindowOptions::new("Typed routes");
    options.initial_logical_size = Size::new(800.0, 560.0);
    let app = Application::new_with_options(options, move |cx| Ui::new(cx).app(router.clone()))
        .expect("valid routes application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native routes application");
}

/// The tabs beside their pages. Each keeps its own, and a press on the open tab
/// goes back to its first one.
fn side_bar(tabs: &RouterTabs<AppRoute, Tab>, cx: &PageContext<'_>) -> Widget {
    let ui = ui_of(cx);
    let current = tabs.current();
    let item = |icon, label: &str, tab| {
        let tabs = tabs.clone();
        ui.nav_item(icon, label, tab == current, move || tabs.go(&tab))
    };
    let router = AppRouter::of(cx);
    let broken = ui.nav_item(icons::ALERT, "Broken link", false, move || {
        router.go(AppRoute::NotFound {
            path: "old/link".into(),
        });
    });
    let items = vec![
        item(icons::HOME, "Home", Tab::Home),
        item(icons::FILE, "Notes", Tab::Notes),
        broken,
    ];
    ui.shell(ui.side("Routes", [("Pages", items)]), tabs.pages())
}

fn ui_of(cx: &PageContext<'_>) -> Ui {
    Ui::of(
        Theme::of(cx).expect("the app has a theme").into(),
        MediaQuery::of(cx).viewport.width < 600.0,
    )
}

/// The page of a route. The compiler asks for every route here.
fn page(route: &AppRoute, favorite: &Signal<Option<usize>>, cx: &PageContext<'_>) -> Widget {
    let ui = ui_of(cx);
    let router = AppRouter::of(cx);
    let (title, text, content) = match route {
        AppRoute::Home => (
            "Home".to_owned(),
            "Each page has a path that the compiler has checked.",
            ui.stack([
                favorite_note(&ui, &router, favorite),
                open_routes(&ui, &router),
            ]),
        ),
        AppRoute::Notes { sort } => (
            "Notes".to_owned(),
            "The order is in the path, so a link keeps it.",
            notes(&ui, &router, sort.unwrap_or(Sort::NewestFirst)),
        ),
        AppRoute::Note { id } if *id < NOTES.len() => {
            let (title, text) = NOTES[*id];
            (title.to_owned(), text, open_routes(&ui, &router))
        }
        AppRoute::Note { id } => (
            format!("No note {id}"),
            "It may have been deleted.",
            open_routes(&ui, &router),
        ),
        AppRoute::PickFavorite => (
            "Favorite".to_owned(),
            "The page gives the note to the one that opened it.",
            ui.card(ui.flow((0..NOTES.len()).map(|id| {
                let router = router.clone();
                FilledButton::new(NOTES[id].0)
                    .on_click(move || {
                        router.pop_with(id);
                    })
                    .into()
            }))),
        ),
        AppRoute::NotFound { path } => (
            format!("No page /{path}"),
            "A path that no route fits leads here.",
            open_routes(&ui, &router),
        ),
    };
    SingleChildScrollView::new(ui.column(&title, text, [content])).into()
}

/// The favorite note, and a page to pick it.
fn favorite_note(
    ui: &Ui,
    router: &AppRouter<AppRoute>,
    favorite: &Signal<Option<usize>>,
) -> Widget {
    let name = favorite.get().map_or("None yet", |id| NOTES[id].0);
    let (router, favorite) = (router.clone(), favorite.clone());
    let pick = OutlinedButton::new("Pick").on_click(move || {
        let favorite = favorite.clone();
        router.push_for_result(AppRoute::PickFavorite, move |picked| {
            if picked.is_some() {
                favorite.set(picked);
            }
        });
    });
    ui.card(ui.stack([ui.fact("Favorite", name), ui.flow([pick.into()])]))
}

/// What is open, and the way back.
fn open_routes(ui: &Ui, router: &AppRouter<AppRoute>) -> Widget {
    let mut lines: Vec<Widget> = vec![ui.label("Open pages").into()];
    let paths = router.stack().into_iter().map(|route| route.to_path());
    lines.extend(paths.map(|path| ui.code(path).into()));
    if router.can_pop() {
        let router = router.clone();
        let back = OutlinedButton::new("Back").on_click(move || {
            router.pop();
        });
        lines.push(ui.flow([back.into()]));
    }
    ui.card(ui.stack(lines))
}

fn notes(ui: &Ui, router: &AppRouter<AppRoute>, sort: Sort) -> Widget {
    let (other, label) = match sort {
        Sort::NewestFirst => (Sort::OldestFirst, "Oldest first"),
        Sort::OldestFirst => (Sort::NewestFirst, "Newest first"),
    };
    let mut ids: Vec<usize> = (0..NOTES.len()).collect();
    if sort == Sort::NewestFirst {
        ids.reverse();
    }
    let sorted = router.clone();
    let sorting = OutlinedButton::new(label)
        .on_click(move || sorted.replace(AppRoute::Notes { sort: Some(other) }));
    let titles = ids.into_iter().map(|id| {
        let router = router.clone();
        FilledButton::new(NOTES[id].0)
            .on_click(move || router.push(AppRoute::Note { id }))
            .into()
    });
    ui.stack([
        ui.flow([sorting.into()]),
        ui.card(ui.flow(titles)),
        open_routes(ui, router),
    ])
}

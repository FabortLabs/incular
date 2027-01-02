//! How the pages of an `AppRouter` move, and what they give back.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
use incular_config::Constraints;
use incular_rendering::PaintCommand;

#[derive(Clone, Debug, PartialEq, Routes)]
enum AppRoute {
    #[route("/")]
    Home,
    #[route("/notes")]
    Notes,
    #[route("/notes/{id}?{tab}")]
    Note { id: u64, tab: Option<String> },
    #[route("/sign-in")]
    SignIn,
}

const fn note(id: u64) -> AppRoute {
    AppRoute::Note { id, tab: None }
}

struct App {
    runtime: Runtime,
    router: AppRouter<AppRoute>,
    clock: Instant,
    /// How many pages the last frame painted.
    painted: usize,
}

impl App {
    fn new(router: AppRouter<AppRoute>) -> Self {
        let provider = MemoryRouteInformationProvider::new("/");
        let router = router.provider(provider);
        let app = WidgetsApp::empty()
            .checked_mode_banner(false)
            .router_widget(router.clone());
        let mut app = Self {
            runtime: Runtime::new(app.into()).expect("mounts"),
            router,
            clock: Instant::now(),
            painted: 0,
        };
        app.frame(0);
        app
    }

    /// Runs the frame that is `millis` after the last one.
    fn frame(&mut self, millis: u64) {
        self.clock += Duration::from_millis(millis);
        let view = Constraints::tight(Size::new(320., 240.));
        let frame = self.runtime.run_frame_at(view, self.clock);
        let list = frame.expect("a frame").0.expanded();
        let texts = list.commands().iter();
        self.painted = texts
            .filter(|command| matches!(command, PaintCommand::GlyphRun { .. }))
            .count();
    }

    /// Runs frames until none is due, and returns how many.
    fn settle(&mut self) -> usize {
        for frames in 0..200 {
            if !self.runtime.frame_requested() {
                return frames;
            }
            self.frame(16);
        }
        panic!("frames without an end");
    }

    fn paths(&self) -> Vec<String> {
        self.router.stack().iter().map(AppRoute::to_path).collect()
    }

    fn back(&mut self) -> bool {
        self.runtime.handle_back_button()
    }
}

/// Shows the path of each page as its text.
fn router() -> AppRouter<AppRoute> {
    AppRouter::new(AppRoute::Home, |route, _| Text::new(route.to_path()).into())
        .transition(|_, _| RouteTransition::fade())
}

type Moves = Rc<RefCell<BTreeMap<String, (String, RouteTransition)>>>;

/// Keeps the transition of each page, and where it came from, by its path.
fn moving_router(moves: &Moves) -> AppRouter<AppRoute> {
    let moves = moves.clone();
    router().transition(move |from, to| {
        let transition = RouteTransition::fade_upwards();
        let entry = (from.to_path(), transition.clone());
        moves.borrow_mut().insert(to.to_path(), entry);
        transition
    })
}

fn progress(moves: &Moves, path: &str) -> f32 {
    let moves = moves.borrow();
    moves[path].1.animation().expect("it is animated").value()
}

fn ready<T>(future: impl Future<Output = T>) -> Option<T> {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

#[test]
fn a_page_leaves_after_its_reverse_animation() {
    let mut app = App::new(router());
    app.settle();
    assert_eq!(app.painted, 1);
    app.router.push(AppRoute::Notes);
    app.frame(16);
    app.frame(16);
    assert_eq!(app.painted, 2, "both show during the transition");
    assert!(app.settle() > 3);
    assert_eq!(app.painted, 1);

    assert!(app.router.pop());
    assert_eq!(app.paths(), ["/"]);
    app.frame(16);
    app.frame(16);
    assert_eq!(app.painted, 2);
    assert!(app.settle() > 3);
    assert_eq!(app.painted, 1);
}

#[test]
fn going_over_several_pages_moves_once() {
    let moves = Moves::default();
    let mut app = App::new(moving_router(&moves));
    app.router.go(note(3));
    app.frame(16);
    app.frame(100);
    assert_eq!(app.painted, 2, "only the top page enters in view");
    let note = progress(&moves, "/notes/3");
    assert!(note > 0. && note < 1., "{note}");
    let from = |path: &str| moves.borrow()[path].0.clone();
    assert_eq!(from("/notes/3"), "/", "the page that was on show");
    assert_eq!(from("/notes"), "/");
    app.settle();
    assert_eq!(progress(&moves, "/notes"), 1., "it is there already");

    app.router.go(AppRoute::Home);
    app.frame(16);
    app.frame(100);
    assert_eq!(app.painted, 2, "only the top page leaves in view");
    app.settle();
    assert_eq!(app.painted, 1);
}

#[test]
fn each_system_has_a_default() {
    use incular_config::TargetPlatform as On;
    let host = On::debug_default_override();
    for platform in On::VALUES {
        On::set_debug_default_override(Some(platform));
        let moves = matches!(platform, On::Android | On::Fuchsia | On::Ios);
        let transition = RouteTransition::platform_default();
        assert_eq!(transition.animation().is_some(), moves, "{platform:?}");
    }
    On::set_debug_default_override(host);
}

#[test]
fn a_page_that_stays_does_not_move_again() {
    let moves = Moves::default();
    let mut app = App::new(moving_router(&moves));
    app.router.push(note(3));
    app.frame(16);
    app.frame(100);
    let before = progress(&moves, "/notes/3");
    let tab = Some("edit".to_owned());
    app.router.replace(AppRoute::Note { id: 3, tab });
    app.frame(16);
    assert!(progress(&moves, "/notes/3") > before);
    assert_eq!(moves.borrow().len(), 1);
    app.settle();
    assert_eq!(app.paths(), ["/", "/notes/3?tab=edit"]);
}

#[test]
fn reduced_motion_cuts_the_way_short() {
    let moves = Moves::default();
    let mut app = App::new(moving_router(&moves));
    let environment = app.runtime.environment();
    app.runtime.set_environment(RuntimeEnvironment {
        reduced_motion: true,
        ..environment
    });
    app.settle();
    app.router.push(AppRoute::Notes);
    app.frame(16);
    app.frame(16);
    assert_eq!(progress(&moves, "/notes"), 1.);
    assert!(app.settle() < 3);
}

#[test]
fn a_hero_flies_both_ways() {
    let flights = Rc::new(Cell::new(0));
    let counted = flights.clone();
    let router = AppRouter::new(AppRoute::Home, move |route, _| {
        let flights = counted.clone();
        let size = if *route == AppRoute::Home { 20. } else { 80. };
        let picture =
            Hero::new("picture", SizedBox::square(size)).flight_shuttle_builder(move |_, _| {
                flights.set(flights.get() + 1);
                SizedBox::expand().into()
            });
        Center::new(picture).into()
    })
    .transition(|_, _| RouteTransition::slide_from_end());
    let mut app = App::new(router);
    app.router.push(AppRoute::Notes);
    app.settle();
    let pushed = flights.get();
    assert!(pushed > 0);
    app.router.pop();
    app.settle();
    assert!(flights.get() > pushed);
}

type Answer = Rc<Cell<Option<Option<u32>>>>;

fn ask(router: &AppRouter<AppRoute>, route: AppRoute) -> Answer {
    let answer = Answer::default();
    router.push_for_result(route, {
        let answer = answer.clone();
        move |value| answer.set(Some(value))
    });
    answer
}

#[test]
fn a_page_gives_its_result_to_who_opened_it() {
    let mut app = App::new(router());
    let answer = ask(&app.router, AppRoute::Notes);
    app.settle();
    assert_eq!(answer.get(), None, "still open");
    assert!(app.router.pop_with(7_u32));
    assert_eq!(answer.get(), Some(Some(7)));
    assert_eq!(app.paths(), ["/"]);
    assert!(!app.router.pop_with(7_u32), "the only page stays");

    // Every other way out gives none.
    let ways: [&dyn Fn(&mut App); 4] = [
        &|app| assert!(app.back()),
        &|app| assert!(app.router.pop()),
        &|app| app.router.go(AppRoute::Home),
        &|app| app.router.replace(AppRoute::Notes),
    ];
    for close in ways {
        let answer = ask(&app.router, note(3));
        app.settle();
        close(&mut app);
        assert_eq!(answer.get(), Some(None));
        app.router.go(AppRoute::Home);
        app.settle();
    }
    // A page above it, and a changed query, leave it open.
    let answer = ask(&app.router, note(3));
    app.router.push(AppRoute::Notes);
    assert!(app.router.pop_with("nobody asked"));
    let tab = Some("edit".to_owned());
    app.router.replace(AppRoute::Note { id: 3, tab });
    assert_eq!(answer.get(), None);
    assert!(app.router.pop_with(8_u32));
    assert_eq!(answer.get(), Some(Some(8)));
}

#[test]
fn who_gets_a_result_can_go_on_from_there() {
    let app = App::new(router());
    let router = app.router.clone();
    app.router.push_for_result(AppRoute::Notes, move |id| {
        router.push(note(id.expect("an id")));
    });
    app.router.pop_with(4_u64);
    assert_eq!(app.paths(), ["/", "/notes/4"]);
}

#[test]
fn a_redirected_page_gives_no_result() {
    let router = router().redirect(|route| (*route == AppRoute::Notes).then_some(AppRoute::SignIn));
    let app = App::new(router);
    let answer = ask(&app.router, AppRoute::Notes);
    assert_eq!(app.paths(), ["/", "/sign-in"]);
    assert_eq!(answer.get(), Some(None));
}

#[test]
fn a_dialog_closes_before_its_page() {
    let asked: Rc<RefCell<Option<PendingRoute<bool>>>> = Rc::default();
    let opens = Rc::new(Cell::new(false));
    let router = AppRouter::new(AppRoute::Home, {
        let (asked, opens) = (asked.clone(), opens.clone());
        move |route, context| {
            if opens.take() {
                let dialog = GeneralDialog::new(Text::new("Sure?"));
                *asked.borrow_mut() = dialog.show(context).ok();
            }
            Text::new(route.to_path()).into()
        }
    });
    let mut app = App::new(router);
    let open = |app: &mut App, id| {
        opens.set(true);
        app.router.push(note(id));
        app.settle();
        let asked = asked.borrow_mut().take();
        assert_eq!(app.painted, 2, "the page and its dialog");
        asked.expect("a dialog")
    };
    let answer = open(&mut app, 1);
    assert!(app.router.pop_with(true));
    assert_eq!(ready(answer.wait()), Some(Some(true)));
    assert_eq!(app.paths(), ["/", "/notes/1"]);
    app.settle();
    assert_eq!(app.painted, 1);

    let _answer = open(&mut app, 2);
    assert!(app.back());
    assert_eq!(app.paths(), ["/", "/notes/1", "/notes/2"]);
    app.settle();
    assert!(app.back());
    assert_eq!(app.paths(), ["/", "/notes/1"]);

    // It goes with the page that opened it.
    let _answer = open(&mut app, 3);
    app.router.go(AppRoute::Home);
    app.settle();
    assert_eq!(app.painted, 1);
}

type Said = Rc<RefCell<Vec<(String, bool, Option<u32>)>>>;

/// A router whose pages can't be popped by Back, and tell of each try. With the
/// navigator that shows them.
fn guarded_app(said: &Said) -> (App, Navigator) {
    let found = Rc::new(RefCell::new(None));
    let (said, navigator) = (said.clone(), found.clone());
    let router = AppRouter::new(AppRoute::Home, move |route, context| {
        *navigator.borrow_mut() = Navigator::maybe_of(context);
        let (path, said) = (route.to_path(), said.clone());
        PopScope::new(Text::new(route.to_path()))
            .can_pop(false)
            .on_pop_invoked_with_any_result(move |did_pop, result| {
                let result = result.and_then(|result| result.downcast_ref().copied());
                said.borrow_mut().push((path.clone(), did_pop, result));
            })
            .into()
    });
    let mut app = App::new(router);
    app.settle();
    let navigator = found.take().expect("a page finds its navigator");
    (app, navigator)
}

#[test]
fn a_page_hears_once_how_it_was_popped() {
    let said = Said::default();
    let (mut app, _) = guarded_app(&said);
    let answer = ask(&app.router, AppRoute::Notes);
    app.settle();
    assert!(app.back(), "the page keeps itself open");
    assert!(app.router.pop_with(7_u32));
    assert_eq!(answer.get(), Some(Some(7)));
    let notes = |did_pop, result| ("/notes".to_owned(), did_pop, result);
    assert_eq!(said.take(), [notes(false, None), notes(true, Some(7))]);

    // Another type still closes the page.
    let answer = ask(&app.router, AppRoute::Notes);
    app.settle();
    assert!(app.router.pop_with("seven"));
    assert_eq!(answer.get(), Some(None));
    assert_eq!(said.take(), [notes(true, None)]);

    // Going elsewhere is no pop.
    app.router.push(AppRoute::Notes);
    app.settle();
    app.router.go(AppRoute::Home);
    app.settle();
    assert_eq!(said.take(), []);
    assert!(!app.router.pop());
    assert_eq!(said.take(), []);
}

#[test]
fn a_page_that_hears_of_its_end_can_open_another() {
    let router: Rc<RefCell<Option<AppRouter<AppRoute>>>> = Rc::default();
    let opens = router.clone();
    let mut app = App::new(AppRouter::new(AppRoute::Home, move |route, _| {
        let opens = opens.clone();
        PopScope::new(Text::new(route.to_path()))
            .on_pop_invoked_with_any_result(move |_, _| {
                if let Some(router) = opens.take() {
                    router.push(note(4));
                }
            })
            .into()
    }));
    let answer = ask(&app.router, AppRoute::Notes);
    app.settle();
    *router.borrow_mut() = Some(app.router.clone());
    assert!(app.router.pop_with(7_u32));
    assert_eq!(app.paths(), ["/", "/notes/4"]);
    assert_eq!(answer.get(), Some(Some(7)));
    app.settle();
    assert_eq!(app.painted, 1);
}

#[test]
fn what_a_page_keeps_for_back_closes_first() {
    let (app, navigator) = guarded_app(&Said::default());
    let closed = Rc::new(Cell::new(0));
    let keep = || {
        let closed = closed.clone();
        let entry = LocalHistoryEntry::new(move || closed.set(closed.get() + 1));
        let page = navigator.current().expect("a page").id;
        assert!(navigator.add_local_history_entry(page, entry));
    };
    let answer = ask(&app.router, AppRoute::Notes);
    keep();
    assert!(app.router.pop());
    assert_eq!((closed.get(), answer.get()), (1, None));
    assert!(app.router.pop_with(7_u32));
    assert_eq!(answer.get(), Some(Some(7)));
    keep();
    assert!(app.router.pop(), "also on the only page");
    assert_eq!((closed.get(), app.paths()), (2, vec!["/".to_owned()]));
}

#[test]
fn a_dialog_over_a_lower_page_is_left_alone() {
    let (app, navigator) = guarded_app(&Said::default());
    let asked = navigator.push_with_result::<bool>(Route::new("dialog", Text::new("Sure?")));
    let answer = ask(&app.router, AppRoute::Notes);
    assert!(app.router.pop_with(7_u32));
    assert_eq!(answer.get(), Some(Some(7)));
    assert!(!asked.is_complete());

    assert!(!app.router.pop_with(7_u32), "it asks for another type");
    assert!(app.router.pop_with(true));
    assert_eq!(ready(asked.wait()), Some(Some(true)));
    assert_eq!(app.paths(), ["/"]);
}

#[test]
fn an_answer_goes_to_who_opened_that_very_page() {
    let is_closed = Rc::new(Cell::new(false));
    let closes = is_closed.clone();
    let router = router().redirect(move |route| {
        (closes.get() && *route == AppRoute::SignIn).then_some(AppRoute::Home)
    });
    let app = App::new(router);
    let (first, third) = (Answer::default(), Answer::default());
    app.router.push_for_result(AppRoute::SignIn, {
        let (router, first, third) = (app.router.clone(), first.clone(), third.clone());
        move |value| {
            first.set(Some(value));
            assert!(router.pop());
            router.push_for_result(AppRoute::Notes, move |value| third.set(Some(value)));
        }
    });
    is_closed.set(true);
    let second = ask(&app.router, AppRoute::Notes);
    assert_eq!(app.paths(), ["/", "/notes"]);
    assert_eq!((first.get(), second.get()), (Some(None), Some(None)));
    assert_eq!(third.get(), None);
    assert!(app.router.pop_with(7_u32));
    assert_eq!(third.get(), Some(Some(7)));
}

#[test]
fn the_router_always_has_a_page() {
    let (mut app, navigator) = guarded_app(&Said::default());
    assert!(navigator.pop().is_none(), "the only page stays");
    let other = || Route::new("other", Text::new("other"));
    assert!(navigator.replace(other()).is_none());
    assert_eq!(app.paths(), ["/"]);

    let ways: [&dyn Fn(&Navigator); 4] = [
        &|navigator| {
            let page = navigator.current().expect("a page").id;
            assert!(navigator.remove_route(page).is_some());
        },
        &|navigator| navigator.set_pages([]).expect("no keys"),
        &|navigator| {
            navigator.push_and_remove_until(other(), |_| false);
        },
        &|navigator| {
            navigator.clear_pop_guard();
            navigator.pop();
        },
    ];
    for close in ways {
        app.router.go(AppRoute::Notes);
        app.settle();
        let answer = ask(&app.router, note(3));
        navigator.set_pages([]).expect("no keys");
        assert_eq!(answer.get(), Some(None));
        assert_eq!(app.router.stack().len(), 1);
        close(&navigator);
        assert_eq!(app.router.stack().len(), 1);
        assert_eq!(app.router.current(), note(3));
        app.settle();
        assert_eq!(app.painted, 1);
        app.router.push(AppRoute::Notes);
        assert!(app.router.pop());
    }
}

#[test]
fn a_back_gesture_moves_the_page_and_closes_it() {
    let moves = Moves::default();
    let mut app = App::new(moving_router(&moves));
    app.router.push(AppRoute::Notes);
    app.settle();
    let at = |progress| {
        let finger = Some(Offset::new(progress * 100., 50.));
        PredictiveBackEvent::new(finger, progress, SwipeEdge::Left)
    };
    for (end, left) in [(BackGestureEvent::Cancel, 2), (BackGestureEvent::Commit, 1)] {
        assert!(
            app.runtime
                .handle_back_gesture(BackGestureEvent::Start(at(0.)))
        );
        app.runtime
            .handle_back_gesture(BackGestureEvent::Update(at(0.4)));
        app.frame(16);
        assert!((progress(&moves, "/notes") - 0.6).abs() < 0.01);
        assert_eq!(app.painted, 2);
        app.runtime.handle_back_gesture(end);
        app.settle();
        assert_eq!(app.router.stack().len(), left);
        assert_eq!(app.painted, 1);
    }
}

#[test]
fn a_new_page_has_a_scroll_position_of_its_own() {
    let seen: Rc<RefCell<Vec<ScrollController>>> = Rc::default();
    let router = AppRouter::new(AppRoute::Home, {
        let seen = seen.clone();
        move |_, context| {
            let controller = PrimaryScrollController::maybe_of(context);
            seen.borrow_mut().extend(controller);
            SizedBox::expand().into()
        }
    });
    let mut app = App::new(router);
    app.router.push(AppRoute::Notes);
    app.settle();
    let seen = seen.borrow();
    assert_eq!(seen.len(), 2);
    assert!(seen[0] != seen[1]);
}

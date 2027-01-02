//! The open pages of an [`AppRouter`](super::AppRouter), which a [`Navigator`]
//! shows with their transitions.

use super::Routes;
use crate::{
    HeroController, HeroControllerScope, Navigator, Page, PageKey, RouteTransition,
    presentation::PageEnding,
};
use incular_widgets::{BuildContext, Builder, PrimaryScrollController, ScrollController, Widget};
use std::{
    any::{Any, type_name},
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

pub(super) type PageBuilder<R> = Rc<dyn Fn(&R, &BuildContext<'_>) -> Widget>;
pub(super) type TransitionBuilder<R> = Rc<dyn Fn(&R, &R) -> RouteTransition>;

pub(super) struct Pages<R> {
    build: PageBuilder<R>,
    pub(super) transition: RefCell<Option<TransitionBuilder<R>>>,
    /// From the bottom up. The navigator shows them in the same order, and
    /// dialogs over the page that opened them.
    open: RefCell<Vec<OpenPage<R>>>,
    navigator: Navigator,
    heroes: HeroController,
    opened: Cell<u64>,
    closed: Rc<Closed>,
}

struct OpenPage<R> {
    route: R,
    path: String,
    page: Page,
    scroll: ScrollController,
}

pub(super) type Value = Box<dyn Any>;
/// Who opened a page for a value.
pub(super) type Waiter = Box<dyn FnOnce(Option<Value>)>;
type Answer = (Waiter, Option<Value>);

/// What the pages that closed leave behind.
#[derive(Default)]
struct Closed {
    /// For those who waited, until the router has said what is open now.
    answers: RefCell<Vec<Answer>>,
    listener: OnceCell<Rc<dyn Listener>>,
}

/// The router that the pages belong to.
pub(super) trait Listener {
    /// The navigator closed a page. Returns whether it was open until now,
    /// which a page that the router itself took away was not.
    fn left(&self, page: &PageKey) -> bool;
    /// That has been said in the page.
    fn closed(&self);
}

/// The end of one opened page, whoever closes it.
struct Ending {
    page: PageKey,
    waiter: RefCell<Option<Waiter>>,
    was_open: Cell<bool>,
    closed: Rc<Closed>,
}

impl PageEnding for Ending {
    fn left(&self) {
        let listener = self.closed.listener.get();
        let was_open = listener.is_some_and(|listener| listener.left(&self.page));
        self.was_open.set(was_open);
    }

    fn finish(&self, value: Option<Value>) {
        if let Some(waiter) = self.waiter.take() {
            self.closed.answers.borrow_mut().push((waiter, value));
        }
        if let Some(listener) = self.closed.listener.get()
            && self.was_open.get()
        {
            listener.closed();
        }
    }
}

/// What decides whether a page stays: its path without the query.
fn page_of(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or(path)
}

impl<R: Routes> Pages<R> {
    pub(super) fn new(build: PageBuilder<R>) -> Self {
        Self {
            build,
            transition: RefCell::default(),
            open: RefCell::default(),
            navigator: Navigator::new(),
            heroes: HeroController::new(),
            opened: Cell::default(),
            closed: Rc::default(),
        }
    }

    /// Tells `listener` of the pages that close. Call it once, before any opens.
    pub(super) fn listen(&self, listener: Rc<dyn Listener>) {
        let is_first = self.closed.listener.set(listener).is_ok();
        debug_assert!(is_first);
    }

    pub(super) fn widget(&self) -> Widget {
        HeroControllerScope::new(self.heroes.clone(), self.navigator.clone()).into()
    }

    pub(super) fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    pub(super) fn routes(&self) -> Vec<R> {
        let open = self.open.borrow();
        open.iter().map(|page| page.route.clone()).collect()
    }

    /// The route on show.
    pub(super) fn current(&self) -> R {
        let open = self.open.borrow();
        open.last().expect("a page is always open").route.clone()
    }

    pub(super) fn len(&self) -> usize {
        self.open.borrow().len()
    }

    /// Shows `routes`, whose order is from the bottom up. Returns whether that
    /// is a change. A new page on top belongs to `waiter`, which hears of its
    /// end. Without one it is told at the next [`Self::answer`].
    pub(super) fn show(&self, routes: Vec<R>, mut waiter: Option<Waiter>) -> bool {
        let paths: Vec<_> = routes.iter().map(R::to_path).collect();
        {
            let mut open = self.open.borrow_mut();
            if open.iter().map(|page| &page.path).eq(&paths) {
                // A route may hold more than its path says.
                let former: Vec<_> = open
                    .iter_mut()
                    .zip(routes)
                    .map(|(page, route)| std::mem::replace(&mut page.route, route))
                    .collect();
                drop(open);
                drop(former);
                self.turn_away(waiter);
                return false;
            }
        }
        let mut former: Vec<_> = self.open.take().into_iter().map(Some).collect();
        let shown = former.iter().flatten().last();
        let shown = shown.map(|page| page.route.clone());
        let top = routes.len().saturating_sub(1);
        let mut below: Option<R> = None;
        let mut open = Vec::with_capacity(routes.len());
        // Widgets of an application, whose drop may use the router.
        let mut retired = Vec::new();
        for (index, (route, path)) in routes.into_iter().zip(paths).enumerate() {
            let stays = former
                .get_mut(index)
                .and_then(|slot| slot.take_if(|former| page_of(&former.path) == page_of(&path)));
            let under = below.replace(route.clone());
            let page = match stays {
                Some(mut page) => {
                    if page.path != path {
                        let child = self.build_page(&route, &page.scroll);
                        retired.push(std::mem::replace(&mut page.page.child, child));
                        page.page.name.clone_from(&path);
                        page.path = path;
                    }
                    page.route = route;
                    page
                }
                None => {
                    let over = shown.as_ref().filter(|_| index == top);
                    let from = over.or(under.as_ref()).or(shown.as_ref());
                    let waiter = waiter.take_if(|_| index == top);
                    self.open_page(from, route, path, waiter)
                }
            };
            open.push(page);
        }
        let pages: Vec<_> = open.iter().map(|page| page.page.clone()).collect();
        *self.open.borrow_mut() = open;
        self.turn_away(waiter);
        self.present(pages);
        drop(former);
        true
    }

    /// Asks for the transitions of the pages that are open already.
    pub(super) fn choose_transitions(&self) {
        let routes = self.routes();
        let transition = self.transition.borrow().clone();
        let Some(transition) = transition else {
            return;
        };
        let chosen: Vec<_> = routes
            .windows(2)
            .map(|pair| transition(&pair[0], &pair[1]))
            .collect();
        let pages: Vec<_> = {
            let mut open = self.open.borrow_mut();
            for (page, transition) in open.iter_mut().skip(1).zip(chosen) {
                page.page.transition = transition;
            }
            open.iter().map(|page| page.page.clone()).collect()
        };
        self.present(pages);
    }

    fn present(&self, pages: Vec<Page>) {
        let shown = self.navigator.set_pages(pages);
        shown.expect("each open page has a key of its own");
    }

    fn open_page(
        &self,
        from: Option<&R>,
        route: R,
        path: String,
        waiter: Option<Waiter>,
    ) -> OpenPage<R> {
        let transition = self.transition.borrow().clone();
        let transition = match (from, transition) {
            (None, _) => RouteTransition::None,
            (Some(from), Some(transition)) => transition(from, &route),
            (Some(_), None) => RouteTransition::platform_default(),
        };
        let opened = self.opened.get();
        self.opened.set(opened + 1);
        let key = PageKey::new(opened.to_string()).expect("a number is a key");
        let scroll = ScrollController::new();
        let child = self.build_page(&route, &scroll);
        let mut page = Page::new(path.clone(), child)
            .key(key.clone())
            .transition(transition);
        page.ending = Some(Rc::new(Ending {
            page: key,
            waiter: RefCell::new(waiter),
            was_open: Cell::default(),
            closed: self.closed.clone(),
        }));
        OpenPage {
            route,
            path,
            page,
            scroll,
        }
    }

    fn build_page(&self, route: &R, scroll: &ScrollController) -> Widget {
        let (build, route) = (self.build.clone(), route.clone());
        let page = Builder::new(move |context| build(&route, context));
        PrimaryScrollController::new(scroll.clone(), page).into()
    }

    /// Tells `waiter` at the next [`Self::answer`] that no page opened for it.
    pub(super) fn turn_away(&self, waiter: Option<Waiter>) {
        let answers = waiter.map(|waiter| (waiter, None));
        self.closed.answers.borrow_mut().extend(answers);
    }

    /// Tells those who waited for pages that have closed. They may use the
    /// router.
    pub(super) fn answer(&self) {
        let answers = self.closed.answers.take();
        for (waiter, value) in answers {
            waiter(value);
        }
    }

    /// Whether a dialog, or another route that is not the router's, is above
    /// the page on show.
    pub(super) fn is_covered(&self) -> bool {
        let open = self.open.borrow();
        let page = open.last().and_then(|page| page.page.key.as_ref());
        !page.is_some_and(|page| self.navigator.has_on_top(page))
    }

    /// Takes out a page that the navigator closed, if it was open.
    pub(super) fn remove(&self, page: &PageKey) -> Option<R> {
        let mut open = self.open.borrow_mut();
        let index = open
            .iter()
            .position(|open| open.page.key.as_ref() == Some(page))?;
        let closed = open.remove(index);
        drop(open);
        Some(closed.route)
    }
}

/// Calls `then` with the value, if it has the type.
pub(super) fn waiter<T: 'static>(then: impl FnOnce(Option<T>) + 'static) -> Waiter {
    Box::new(move |value| {
        let value = value.map(|value| value.downcast().map(|value| *value));
        if let Some(Err(_)) = value {
            super::report(format!(
                "A page that was opened for a {} closed with another type.",
                type_name::<T>()
            ));
        }
        then(value.and_then(Result::ok));
    })
}

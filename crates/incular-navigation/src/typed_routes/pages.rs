//! Open pages of an [`AppRouter`](super::AppRouter), which a [`Navigator`]
//! shows with their transitions. The router has one list of them, and one more
//! for each open tab of a shell.

use super::Routes;
use crate::{
    HeroController, HeroControllerScope, Navigator, Page, PageKey, PopDecision, Route,
    RouteTransition, presentation::PageEnding,
};
use incular_widgets::{BuildContext, Builder, PrimaryScrollController, ScrollController, Widget};
use std::{
    any::{Any, type_name},
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
};

pub(super) type PageBuilder<R> = Rc<dyn Fn(&R, &BuildContext<'_>) -> Widget>;
pub(super) type TransitionBuilder<R> = Rc<dyn Fn(&R, &R) -> RouteTransition>;

/// What the lists of a router have in common.
pub(super) struct Shared<R> {
    pub(super) build: PageBuilder<R>,
    pub(super) transition: RefCell<Option<TransitionBuilder<R>>>,
    /// Of pages that closed, until the router has said what is open now.
    answers: RefCell<Vec<Answer>>,
    /// Called once the navigator has closed a page that was open.
    pub(super) closed: RefCell<Option<Rc<dyn Fn()>>>,
}

impl<R> Shared<R> {
    pub(super) fn new(build: PageBuilder<R>) -> Rc<Self> {
        Rc::new(Self {
            build,
            transition: RefCell::default(),
            answers: RefCell::default(),
            closed: RefCell::default(),
        })
    }

    /// Tells `waiter` at the next [`Self::answer`] that no page opened for it.
    pub(super) fn turn_away(&self, waiter: Option<Waiter>) {
        let answers = waiter.map(|waiter| (waiter, None));
        self.answers.borrow_mut().extend(answers);
    }

    /// Tells those who waited for pages that have closed. They may use the
    /// router.
    pub(super) fn answer(&self) {
        let answers = self.answers.take();
        for (waiter, value) in answers {
            waiter(value);
        }
    }
}

pub(super) struct Pages<R> {
    shared: Rc<Shared<R>>,
    /// From the bottom up. The navigator shows them in the same order, and
    /// dialogs over the page that opened them.
    open: RefCell<Vec<OpenPage<R>>>,
    navigator: Navigator,
    view: OnceCell<Widget>,
    opened: Cell<u64>,
    this: Weak<Self>,
}

/// What a page shows.
pub(super) enum Content<R> {
    Route(R),
    /// A shell, with the route on show in it.
    Shell(R, Widget),
}

struct OpenPage<R> {
    /// For a shell the route on show in it.
    route: R,
    /// What tells pages apart: none for a shell.
    path: Option<String>,
    page: Page,
    scroll: ScrollController,
    ending: Rc<Ending<R>>,
}

pub(super) type Value = Box<dyn Any>;
/// Who opened a page for a value.
pub(super) type Waiter = Box<dyn FnOnce(Option<Value>)>;
type Answer = (Waiter, Option<Value>);

/// The end of one opened page, whoever closes it.
struct Ending<R> {
    page: PageKey,
    pages: Weak<Pages<R>>,
    shared: Rc<Shared<R>>,
    waiter: RefCell<Option<Waiter>>,
    was_open: Cell<bool>,
}

impl<R> Ending<R> {
    fn answer(&self, value: Option<Value>) {
        let answer = self.waiter.take().map(|waiter| (waiter, value));
        self.shared.answers.borrow_mut().extend(answer);
    }
}

impl<R: Routes> PageEnding for Ending<R> {
    /// A page that the router itself took away is not open any more.
    fn left(&self) {
        let pages = self.pages.upgrade();
        let was_open = pages.is_some_and(|pages| pages.leave(&self.page));
        self.was_open.set(was_open);
    }

    fn finish(&self, value: Option<Value>) {
        self.answer(value);
        let closed = self.shared.closed.borrow().clone();
        if let Some(closed) = closed.filter(|_| self.was_open.get()) {
            closed();
        }
    }
}

/// What decides whether a page stays: its path without the query.
fn page_of(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or(path)
}

impl<R: Routes> Pages<R> {
    pub(super) fn new(shared: &Rc<Shared<R>>) -> Rc<Self> {
        let pages = Rc::new_cyclic(|this: &Weak<Self>| Self {
            shared: shared.clone(),
            open: RefCell::default(),
            navigator: Navigator::new(),
            view: OnceCell::new(),
            opened: Cell::default(),
            this: this.clone(),
        });
        let this = pages.this.clone();
        pages.navigator.set_pop_guard(move |_| {
            if this.upgrade().is_none_or(|pages| pages.can_close()) {
                PopDecision::Allow
            } else {
                PopDecision::Deny
            }
        });
        pages
    }

    /// The same widget each time, so that a rebuild around it is none of it.
    pub(super) fn widget(&self) -> Widget {
        let view = self.view.get_or_init(|| {
            HeroControllerScope::new(HeroController::new(), self.navigator.clone()).into()
        });
        view.clone()
    }

    pub(super) fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    /// The routes of the pages, without the shell.
    pub(super) fn routes(&self) -> Vec<R> {
        let open = self.open.borrow();
        let routes = open.iter().filter(|page| page.path.is_some());
        routes.map(|page| page.route.clone()).collect()
    }

    /// How many pages are open, with the shell.
    pub(super) fn len(&self) -> usize {
        self.open.borrow().len()
    }

    /// The route on show. For a shell the one in it.
    pub(super) fn current(&self) -> Option<R> {
        let open = self.open.borrow();
        open.last().map(|page| page.route.clone())
    }

    /// Whether the shell is on show.
    pub(super) fn shows_shell(&self) -> bool {
        let open = self.open.borrow();
        open.last().is_some_and(|page| page.path.is_none())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.open.borrow().is_empty()
    }

    /// The place of the shell.
    pub(super) fn shell(&self) -> Option<usize> {
        let open = self.open.borrow();
        open.iter().position(|page| page.path.is_none())
    }

    /// Shows `contents`, whose order is from the bottom up. Returns whether
    /// that is a change. A new page on top belongs to `waiter`, which hears of
    /// its end. Without one it is turned away.
    pub(super) fn show(&self, contents: Vec<Content<R>>, mut waiter: Option<Waiter>) -> bool {
        let contents: Vec<_> = contents
            .into_iter()
            .map(|content| match content {
                Content::Route(route) => (Some(route.to_path()), route, None),
                Content::Shell(route, shell) => (None, route, Some(shell)),
            })
            .collect();
        {
            let mut open = self.open.borrow_mut();
            let paths = contents.iter().map(|(path, ..)| path);
            if open.iter().map(|page| &page.path).eq(paths) {
                // A route may hold more than its path says.
                let former: Vec<_> = open
                    .iter_mut()
                    .zip(contents)
                    .map(|(page, (_, route, _))| std::mem::replace(&mut page.route, route))
                    .collect();
                drop(open);
                drop(former);
                self.shared.turn_away(waiter);
                return false;
            }
        }
        let mut former: Vec<_> = self.open.take().into_iter().map(Some).collect();
        let shown = former.iter().flatten().last();
        let shown = shown.map(|page| page.route.clone());
        let top = contents.len().saturating_sub(1);
        let mut below: Option<R> = None;
        let mut next = 0;
        let mut open = Vec::with_capacity(contents.len());
        // Widgets of an application, whose drop may use the router.
        let mut retired = Vec::new();
        for (index, (path, route, shell)) in contents.into_iter().enumerate() {
            let stays = match &path {
                // Pages between those that stay may be gone.
                Some(path) => {
                    let found = former[next..].iter().position(|slot| {
                        let former = slot.as_ref().and_then(|page| page.path.as_deref());
                        former.is_some_and(|former| page_of(former) == page_of(path))
                    });
                    found.and_then(|ahead| {
                        next += ahead + 1;
                        former[next - 1].take()
                    })
                }
                None => former
                    .iter_mut()
                    .find_map(|slot| slot.take_if(|former| former.path.is_none())),
            };
            let under = below.replace(route.clone());
            let page = match stays {
                Some(mut page) => {
                    if page.path != path {
                        let child = self.build_page(&route, &page.scroll);
                        retired.push(std::mem::replace(&mut page.page.child, child));
                        page.page.name = path.clone().unwrap_or_default();
                        page.path = path;
                    }
                    page.route = route;
                    page
                }
                None => {
                    let over = shown.as_ref().filter(|_| index == top);
                    let from = over.or(under.as_ref()).or(shown.as_ref());
                    let waiter = waiter.take_if(|_| index == top);
                    self.open_page(from, (path, route, shell), waiter)
                }
            };
            open.push(page);
        }
        let pages: Vec<_> = open.iter().map(|page| page.page.clone()).collect();
        *self.open.borrow_mut() = open;
        self.shared.turn_away(waiter);
        let shown = self.navigator.set_pages(pages);
        shown.expect("each open page has a key of its own");
        drop(former);
        true
    }

    /// Answers who waits for the pages, which stay as they are while the shell
    /// around them leaves.
    pub(super) fn give_up(&self) {
        for page in &*self.open.borrow() {
            page.ending.answer(None);
        }
    }

    /// Gives `value` to who waits for the page on show, before its shell leaves.
    pub(super) fn give(&self, value: Option<Value>) {
        if let Some(page) = self.open.borrow().last() {
            page.ending.answer(value);
        }
    }

    fn open_page(
        &self,
        from: Option<&R>,
        (path, route, shell): (Option<String>, R, Option<Widget>),
        waiter: Option<Waiter>,
    ) -> OpenPage<R> {
        let transition = self.shared.transition.borrow().clone();
        let transition = match (from, transition) {
            (None, _) => RouteTransition::None,
            (Some(from), Some(transition)) => transition(from, &route),
            (Some(_), None) => RouteTransition::platform_default(),
        };
        let opened = self.opened.get();
        self.opened.set(opened + 1);
        let key = PageKey::new(opened.to_string()).expect("a number is a key");
        let scroll = ScrollController::new();
        let child = shell.unwrap_or_else(|| self.build_page(&route, &scroll));
        let ending = Rc::new(Ending {
            page: key.clone(),
            pages: self.this.clone(),
            shared: self.shared.clone(),
            waiter: RefCell::new(waiter),
            was_open: Cell::default(),
        });
        let mut page = Page::new(path.clone().unwrap_or_default(), child)
            .key(key)
            .transition(transition);
        page.ending = Some(ending.clone());
        OpenPage {
            route,
            path,
            page,
            scroll,
            ending,
        }
    }

    fn build_page(&self, route: &R, scroll: &ScrollController) -> Widget {
        let (build, route) = (self.shared.build.clone(), route.clone());
        let page = Builder::new(move |context| build(&route, context));
        PrimaryScrollController::new(scroll.clone(), page).into()
    }

    /// Whether a dialog, or another route that is not the router's, is above
    /// the page on show.
    pub(super) fn is_covered(&self) -> bool {
        let open = self.open.borrow();
        let page = open.last().and_then(|page| page.page.key.as_ref());
        page.is_some_and(|page| !self.navigator.has_on_top(page))
    }

    /// Whether the navigator can close something without closing the only page.
    pub(super) fn can_close(&self) -> bool {
        let is_kept_open = || {
            let top = |routes: &mut dyn DoubleEndedIterator<Item = &Route>| {
                routes.next_back().map(|route| route.id)
            };
            let top = self.navigator.with_routes(top);
            top.is_some_and(|top| self.navigator.will_handle_pop_internally(top))
        };
        self.len() > 1 || self.is_covered() || is_kept_open()
    }

    /// Takes out a page that the navigator closed. Returns whether it was open.
    fn leave(&self, page: &PageKey) -> bool {
        let (closed, is_last) = {
            let mut open = self.open.borrow_mut();
            let at = |open: &OpenPage<R>| open.page.key.as_ref() == Some(page);
            let Some(index) = open.iter().position(at) else {
                return false;
            };
            (open.remove(index), open.is_empty())
        };
        if is_last {
            // Something took the last page out of the navigator.
            self.show(
                vec![match closed.path {
                    Some(_) => Content::Route(closed.route),
                    None => Content::Shell(closed.route, closed.page.child),
                }],
                None,
            );
        }
        true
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

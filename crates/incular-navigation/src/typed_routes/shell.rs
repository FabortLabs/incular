//! Tabs that keep their pages, in a shell around them.

use super::{
    AppRouter, Routes,
    pages::{Content, Pages, Shared, Waiter},
};
use incular_widgets::{BuildContext, Builder, SizedBox, Stack, StackFit, Widget};
use std::{cell::Cell, rc::Rc};

type TabOf<R> = dyn Fn(&R) -> Option<usize>;
type ShellBuilder<R> = dyn Fn(Rc<Tabs<R>>, &BuildContext<'_>) -> Widget;

/// What an app says of its shell. Tabs go by their place in `first`.
pub(super) struct Shell<R: Routes> {
    first: Vec<R>,
    tab_of: Box<TabOf<R>>,
    build: Rc<ShellBuilder<R>>,
}

/// An open shell. It stays as it was while it moves out.
pub(super) struct Tabs<R> {
    /// The pages of each tab, none before it is first shown.
    pages: Vec<Rc<Pages<R>>>,
    current: Cell<usize>,
}

impl<R: Routes> Tabs<R> {
    pub(super) fn current(&self) -> &Pages<R> {
        &self.pages[self.current.get()]
    }

    /// The routes of the other tabs that have been opened.
    pub(super) fn parked(&self) -> Vec<(usize, Vec<R>)> {
        let pages = self.pages.iter().enumerate();
        pages
            .filter(|(tab, pages)| *tab != self.current.get() && !pages.is_empty())
            .map(|(tab, pages)| (tab, pages.routes()))
            .collect()
    }

    /// Shows `routes` in `tab`. Returns whether that is a change.
    pub(super) fn show(&self, tab: usize, routes: Vec<R>, waiter: Option<Waiter>) -> bool {
        let moved = self.current.replace(tab) != tab;
        self.fill(tab, routes, waiter) || moved
    }

    pub(super) fn fill(&self, tab: usize, routes: Vec<R>, waiter: Option<Waiter>) -> bool {
        self.pages[tab].show(routes.into_iter().map(Content::Route).collect(), waiter)
    }

    pub(super) fn give_up(&self) {
        for pages in &self.pages {
            pages.give_up();
        }
    }

    /// The pages of all tabs, of which one shows.
    fn view(&self) -> Widget {
        let current = self.current.get();
        let tabs = self.pages.iter().enumerate().map(|(tab, pages)| {
            let pages = if pages.is_empty() {
                SizedBox::shrink().into()
            } else {
                pages.widget()
            };
            pages
                .overlay_entry_visibility(tab == current, false)
                .with_key(tab.to_string().as_str())
        });
        Stack::new(tabs).fit(StackFit::Expand).into()
    }
}

impl<R: Routes> Shell<R> {
    pub(super) fn new<T: Clone + PartialEq + 'static>(
        tabs: impl IntoIterator<Item = (T, R)>,
        tab_of: impl Fn(&R) -> Option<T> + 'static,
        build: impl Fn(&RouterTabs<R, T>, &BuildContext<'_>) -> Widget + 'static,
    ) -> Self {
        let (names, first): (Rc<[T]>, Vec<_>) = {
            let (names, first): (Vec<_>, _) = tabs.into_iter().unzip();
            (names.into(), first)
        };
        let known = names.clone();
        Self {
            first,
            tab_of: Box::new(move |route| {
                let tab = tab_of(route)?;
                known.iter().position(|known| *known == tab)
            }),
            build: Rc::new(move |open, context| {
                let router = AppRouter::of(context);
                let names = names.clone();
                build(
                    &RouterTabs {
                        router,
                        open,
                        names,
                    },
                    context,
                )
            }),
        }
    }

    pub(super) fn tab_of(&self, route: &R) -> Option<usize> {
        (self.tab_of)(route)
    }

    pub(super) fn first(&self, tab: usize) -> R {
        self.first[tab].clone()
    }

    /// The tab that starts at `path`, as [`Self::first`] prints it.
    pub(super) fn tab_at(&self, path: &str) -> Option<usize> {
        self.first.iter().position(|first| first.to_path() == path)
    }

    /// Where the routes in the shell start and end, and their tab. All after the
    /// first one with a tab are in it, until one without.
    pub(super) fn part_of(&self, routes: &[R]) -> Option<(usize, usize, usize)> {
        let has_tab = |route| self.tab_of(route).is_some();
        let start = routes.iter().position(has_tab)?;
        let end = routes[start..].iter().position(|route| !has_tab(route));
        let end = end.map_or(routes.len(), |end| start + end);
        Some((start, end, self.tab_of(&routes[start])?))
    }

    pub(super) fn open(&self, shared: &Rc<Shared<R>>) -> Rc<Tabs<R>> {
        let pages = self.first.iter().map(|_| Pages::new(shared));
        Rc::new(Tabs {
            pages: pages.collect(),
            current: Cell::default(),
        })
    }

    pub(super) fn widget(&self, tabs: &Rc<Tabs<R>>) -> Widget {
        let (build, tabs) = (self.build.clone(), tabs.clone());
        Builder::new(move |context| build(tabs.clone(), context)).into()
    }
}

/// The tabs of an [`AppRouter::shell`], for its bar.
pub struct RouterTabs<R: Routes, T> {
    router: AppRouter<R>,
    open: Rc<Tabs<R>>,
    names: Rc<[T]>,
}

impl<R: Routes, T: Clone + PartialEq + 'static> RouterTabs<R, T> {
    /// The tab on show. A builder that reads it builds again when it changes.
    #[must_use]
    pub fn current(&self) -> T {
        self.router.track();
        self.names[self.open.current.get()].clone()
    }

    /// Shows `tab` with the pages that were open in it. The one on show goes
    /// back to its first page.
    pub fn go(&self, tab: &T) {
        if let Some(tab) = self.names.iter().position(|known| known == tab) {
            self.router.go_tab(tab);
        }
    }

    /// The pages of the tab on show. Put it in the shell once. Other tabs keep
    /// their pages and state in it, but don't animate, take focus or input, or
    /// speak to a screen reader.
    #[must_use]
    pub fn pages(&self) -> Widget {
        let (router, open) = (self.router.clone(), self.open.clone());
        Builder::new(move |_| {
            router.track();
            open.view()
        })
        .into()
    }
}

impl<R: Routes, T> Clone for RouterTabs<R, T> {
    fn clone(&self) -> Self {
        Self {
            router: self.router.clone(),
            open: self.open.clone(),
            names: self.names.clone(),
        }
    }
}

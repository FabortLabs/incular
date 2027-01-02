//! Lists that load page by page.

use std::{future::Future, rc::Rc, sync::Arc};

use serde::Serialize;

use super::{Load, LoadMore, Merge, Query, QueryError, QueryHandle};
use crate::tasks::{MaybeSend, MaybeSync};

/// The pages of a list that were loaded so far, from [`Query::paged`].
#[derive(Debug, PartialEq)]
pub struct QueryPages<T, C> {
    /// Shared, so that a further page does not copy the ones before it.
    pages: Vec<Rc<Vec<T>>>,
    next: Option<C>,
}

impl<T, C> QueryPages<T, C> {
    /// A list of one page, to fill the cache with [`QueryHandle::set`]. `next`
    /// is what the loader gets for the page after it, or `None` if this is all.
    #[must_use]
    pub fn new(items: Vec<T>, next: Option<C>) -> Self {
        Self {
            pages: vec![Rc::new(items)],
            next,
        }
    }

    /// Every loaded item, in order.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.pages.iter().flat_map(|page| page.iter())
    }

    /// The item at `index` in all pages, for lists that build only the rows
    /// on screen.
    #[must_use]
    pub fn get(&self, mut index: usize) -> Option<&T> {
        for page in &self.pages {
            if let Some(item) = page.get(index) {
                return Some(item);
            }
            index -= page.len();
        }
        None
    }

    /// How many items are loaded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pages.iter().map(|page| page.len()).sum()
    }

    /// Whether no items are loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.iter().all(|page| page.is_empty())
    }

    /// Whether [`QueryHandle::load_more`] can load another page.
    #[must_use]
    pub const fn has_more(&self) -> bool {
        self.next.is_some()
    }

    /// The items of each page, to change them in [`QueryHandle::update`] or
    /// [`QueryHandle::optimistic`].
    pub fn pages_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut Vec<T>>
    where
        T: Clone,
    {
        self.pages.iter_mut().map(Rc::make_mut)
    }
}

impl<T, C: Clone> Clone for QueryPages<T, C> {
    fn clone(&self) -> Self {
        Self {
            pages: self.pages.clone(),
            next: self.next.clone(),
        }
    }
}

impl<T, C, E> Query<QueryPages<T, C>, E>
where
    T: Send + 'static,
    C: Clone + Send + 'static,
    E: Send + 'static,
{
    /// Describes a list that `load` fetches page by page. It gets `None` for
    /// the first page, and returns the items with what it needs for the next
    /// page, or `None` after the last one.
    ///
    /// [`QueryHandle::load_more`] adds a page. Loading the list again loads as
    /// many pages as there were, one after the other, and all of them again if
    /// one fails: give long lists a longer [`Query::stale_after`]. See
    /// [`Query::new`] for the key.
    ///
    /// # Panics
    ///
    /// Panics if the key cannot be written as JSON.
    #[must_use]
    #[track_caller]
    pub fn paged<F, Fut>(key: impl Serialize, load: F) -> Self
    where
        F: Fn(Option<C>) -> Fut + MaybeSend + MaybeSync + 'static,
        Fut: Future<Output = Result<(Vec<T>, Option<C>), E>> + MaybeSend + 'static,
    {
        let load = Arc::new(load);
        let next = load.clone();
        let all: Load<QueryPages<T, C>, E> = Rc::new(move |current| {
            let wanted = current.map_or(1, |list| list.pages.len().max(1));
            let load = load.clone();
            Box::pin(async move {
                let (first, mut next) = load(None).await?;
                let mut pages = vec![first];
                while pages.len() < wanted
                    && let Some(cursor) = next.take()
                {
                    let (page, following) = load(Some(cursor)).await?;
                    pages.push(page);
                    next = following;
                }
                Ok(Box::new(move |_: Option<&QueryPages<T, C>>| QueryPages {
                    pages: pages.into_iter().map(Rc::new).collect(),
                    next,
                }) as Merge<_>)
            })
        });
        let more: LoadMore<QueryPages<T, C>, E> = Rc::new(move |current| {
            let page = next(Some(current.next.clone()?));
            Some(Box::pin(async move {
                let (page, next) = page.await?;
                Ok(Box::new(move |current: Option<&QueryPages<T, C>>| {
                    let mut pages = current.map_or_else(Vec::new, |list| list.pages.clone());
                    pages.push(Rc::new(page));
                    QueryPages { pages, next }
                }) as Merge<_>)
            }))
        });
        Self::with_loader::<F>(&key, all, Some(more))
    }
}

impl<T, C, E> QueryHandle<QueryPages<T, C>, E>
where
    T: PartialEq + 'static,
    C: PartialEq + 'static,
    E: Send + 'static,
{
    /// Loads the next page and adds it to the list. Call it as often as the end
    /// of the list comes into view, from a callback, a builder or a list row.
    ///
    /// Does nothing before the first and after the last page, or while a page
    /// loads. While the list loads again, the page follows when that is done.
    /// After a page failed, only [`QueryHandle::retry`] or a new load of the
    /// list gets further, so that a row that is built again does not try
    /// without end.
    pub fn load_more(&self) {
        self.start_load_more();
    }

    /// Tries again what failed, for the button beside an error: the next page,
    /// or the list. Does nothing while something loads.
    pub fn retry(&self) {
        self.retry_failed();
    }

    /// Whether the next page is being loaded, not the list again.
    #[must_use]
    pub fn is_loading_more(&self) -> bool {
        self.is_loading_page()
    }

    /// Why the next page did not load.
    /// [`QueryHandle::error`] also reports the errors of the list.
    #[must_use]
    pub fn load_more_error(&self) -> Option<QueryError<E>> {
        self.page_error()
    }
}

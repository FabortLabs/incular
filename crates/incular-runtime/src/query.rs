//! Server data: loaded when a builder first needs it, shared by key, kept
//! while it is in use and refreshed when it is old.

mod cache;
mod entry;
mod pages;

use std::{
    any::{TypeId, type_name},
    fmt,
    future::Future,
    rc::Rc,
    time::Duration,
};

use incular_widgets::BuildContext;
use serde::Serialize;

pub use cache::QueryCache;
pub(crate) use cache::resume_all;
pub use entry::QueryHandle;
pub use pages::QueryPages;

use crate::tasks::{BoxFuture, MaybeSend};

const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// What a load does to the value the cache has so far.
type Merge<T> = Box<dyn FnOnce(Option<&T>) -> T + Send>;
type LoadFuture<T, E> = BoxFuture<Result<Merge<T>, E>>;
/// Starts loading. It sees the value the cache has, to load as many pages.
type Load<T, E> = Rc<dyn Fn(Option<&T>) -> LoadFuture<T, E>>;
/// Starts loading what follows a value, or returns `None` at its end.
type LoadMore<T, E> = Rc<dyn Fn(&T) -> Option<LoadFuture<T, E>>>;

/// How to load one piece of server data, and the key it is shared under.
///
/// Describe a query in a function and watch it where its data is shown:
///
/// ```
/// use incular_runtime::{Query, QueryState};
/// use incular_widgets::{BuildContext, Text, Widget};
///
/// fn user(id: u64) -> Query<String, std::io::Error> {
///     Query::new(("user", id), move || async move { Ok(format!("User {id}")) })
/// }
///
/// fn name(context: &BuildContext<'_>) -> Widget {
///     match user(7).watch(context).state() {
///         QueryState::Loading => Text::new("Loading").into(),
///         QueryState::Ready(name) => Text::new(name.as_str()).into(),
///         QueryState::Error(error) => Text::new(error.to_string()).into(),
///     }
/// }
/// ```
///
/// A query holds no data and is cheap to make in each build. The data is in
/// the [`QueryCache`] above the builder.
pub struct Query<T, E> {
    /// The elements of a JSON array, as text.
    key: String,
    /// The type of the loader, which tells apart the functions that describe
    /// queries.
    origin: TypeId,
    load: Load<T, E>,
    more: Option<LoadMore<T, E>>,
    policy: Policy<E>,
}

type RetryIf<E> = Rc<dyn Fn(&E) -> bool>;

struct Policy<E> {
    stale_after: Duration,
    keep_for: Duration,
    retries: u32,
    retry_delay: Duration,
    retry_if: Option<RetryIf<E>>,
    keep_previous: bool,
}

impl<T: Send + 'static, E: Send + 'static> Query<T, E> {
    /// Describes data that `load` fetches.
    ///
    /// Queries with equal keys and types share one load and one value, so put
    /// everything `load` depends on into the key: `"todos"`, `("todos", page)`
    /// or `("todos", &filter)`. A key is anything `serde` can serialize; its
    /// map entries must have a stable order, which those of `HashMap` do not.
    ///
    /// `load` runs on the UI thread and returns a future that runs on Tokio.
    /// In browsers the future runs on the page and need not be `Send`.
    ///
    /// # Panics
    ///
    /// Panics if the key cannot be written as JSON, such as a map whose keys
    /// are structs.
    #[must_use]
    #[track_caller]
    pub fn new<F, Fut>(key: impl Serialize, load: F) -> Self
    where
        F: Fn() -> Fut + 'static,
        Fut: Future<Output = Result<T, E>> + MaybeSend + 'static,
    {
        Self::with_loader::<F>(
            &key,
            Rc::new(move |_| {
                let value = load();
                Box::pin(async move {
                    let value = value.await?;
                    Ok(Box::new(move |_: Option<&T>| value) as Merge<T>)
                })
            }),
            None,
        )
    }
}

impl<T: 'static, E: Send + 'static> Query<T, E> {
    #[track_caller]
    fn with_loader<F: 'static>(
        key: &impl Serialize,
        load: Load<T, E>,
        more: Option<LoadMore<T, E>>,
    ) -> Self {
        Self {
            key: key_text(key),
            origin: TypeId::of::<F>(),
            load,
            more,
            policy: Policy {
                stale_after: Duration::from_secs(30),
                keep_for: Duration::from_secs(5 * 60),
                retries: 3,
                retry_delay: Duration::from_secs(1),
                retry_if: None,
                keep_previous: false,
            },
        }
    }

    /// How old the data may get before it counts as stale; 30 seconds unless
    /// set. Stale data stays visible, and is loaded again when another builder
    /// starts to watch it, the user returns to the app or the device is
    /// connected to a network again. `Duration::MAX`
    /// keeps it until it is invalidated. Only a load that succeeds makes data
    /// fresh: after a failure, the next builder to watch tries again.
    #[must_use]
    pub const fn stale_after(mut self, age: Duration) -> Self {
        self.policy.stale_after = age;
        self
    }

    /// How long the data stays in memory after the last builder stopped
    /// watching it, at least; 5 minutes unless set.
    #[must_use]
    pub const fn keep_for(mut self, time: Duration) -> Self {
        self.policy.keep_for = time;
        self
    }

    /// How often a failed load is tried again before the query reports the
    /// error; 3 times unless set. A load that panics is not tried again.
    #[must_use]
    pub const fn retries(mut self, count: u32) -> Self {
        self.policy.retries = count;
        self
    }

    /// The wait before the first retry; one second unless set. It doubles with
    /// each further one, up to 30 seconds. A builder that starts to watch
    /// sooner than this after the query failed does not try again either.
    #[must_use]
    pub const fn retry_delay(mut self, delay: Duration) -> Self {
        self.policy.retry_delay = delay;
        self
    }

    /// Retries only errors for which `retry` is true, such as a lost
    /// connection but not a missing page.
    #[must_use]
    pub fn retry_if(mut self, retry: impl Fn(&E) -> bool + 'static) -> Self {
        self.policy.retry_if = Some(Rc::new(retry));
        self
    }

    /// Shows what the builder watched before from the same function until this
    /// key has data. Turning to the next page then does not flash a spinner;
    /// [`QueryHandle::is_previous`] tells the difference. Other builders of
    /// this key do not see that data.
    ///
    /// A builder that watches several keys from one function this way pairs
    /// them with those of its last build in the order of the calls.
    #[must_use]
    pub const fn keep_previous(mut self) -> Self {
        self.policy.keep_previous = true;
        self
    }
}

impl<T: PartialEq + 'static, E: Send + 'static> Query<T, E> {
    /// Returns the data and keeps it fresh while the builder of `context`
    /// calls this. Missing data starts to load; stale data does too, and data
    /// that failed to load, if the builder did not watch it in its last build.
    ///
    /// Builders may call this in conditions and loops.
    ///
    /// # Panics
    ///
    /// Panics if no ancestor provides a [`QueryCache`].
    #[must_use]
    #[track_caller]
    pub fn watch(&self, context: &BuildContext<'_>) -> QueryHandle<T, E> {
        QueryCache::of(context).entry(self).watch(self)
    }
}

impl<E> Policy<E> {
    /// The wait before trying again after `attempt` retries failed with
    /// `error`, or `None` to give up.
    fn retry(&self, attempt: u32, error: &E) -> Option<Duration> {
        let again =
            attempt < self.retries && self.retry_if.as_ref().is_none_or(|retry| retry(error));
        again.then(|| {
            self.retry_delay
                .saturating_mul(2_u32.saturating_pow(attempt))
                .min(MAX_RETRY_DELAY)
        })
    }
}

impl<E> Clone for Policy<E> {
    fn clone(&self) -> Self {
        Self {
            retry_if: self.retry_if.clone(),
            ..*self
        }
    }
}

impl<T, E> Clone for Query<T, E> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            origin: self.origin,
            load: self.load.clone(),
            more: self.more.clone(),
            policy: self.policy.clone(),
        }
    }
}

impl<T, E> fmt::Debug for Query<T, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Query<{}>([{}])", type_name::<T>(), self.key)
    }
}

/// What a query has to show.
#[derive(Debug)]
pub enum QueryState<T, E> {
    /// There is no data yet.
    Loading,
    /// The data. A later load can be running or have failed; see
    /// [`QueryHandle::is_fetching`] and [`QueryHandle::error`].
    Ready(Rc<T>),
    /// There is no data, because loading it failed.
    Error(QueryError<E>),
}

impl<T, E> Clone for QueryState<T, E> {
    fn clone(&self) -> Self {
        match self {
            Self::Loading => Self::Loading,
            Self::Ready(data) => Self::Ready(data.clone()),
            Self::Error(error) => Self::Error(error.clone()),
        }
    }
}

/// Why data was not loaded or saved.
#[derive(Debug)]
#[non_exhaustive]
pub enum QueryError<E> {
    /// The error the future returned.
    Failed(Rc<E>),
    /// The future panicked, or the function that makes it.
    Panicked,
}

impl<E> Clone for QueryError<E> {
    fn clone(&self) -> Self {
        match self {
            Self::Failed(error) => Self::Failed(error.clone()),
            Self::Panicked => Self::Panicked,
        }
    }
}

impl<E: fmt::Display> fmt::Display for QueryError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(error) => error.fmt(formatter),
            Self::Panicked => formatter.write_str("the operation panicked"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for QueryError<E> {}

/// The key as the elements of a JSON array. A key that is no list is the
/// only element.
#[track_caller]
fn key_text(key: &impl Serialize) -> String {
    let mut text = serde_json::to_string(key)
        .unwrap_or_else(|error| panic!("a query key must be serializable as JSON: {error}"));
    if text.starts_with('[') {
        text.pop();
        text.remove(0);
    }
    text
}

/// Whether the elements of `key` start with those of `prefix`.
fn key_starts_with(key: &str, prefix: &str) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|rest| prefix.is_empty() || rest.is_empty() || rest.starts_with(','))
}

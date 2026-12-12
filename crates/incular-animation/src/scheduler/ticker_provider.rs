//! Owned single-use and multi-ticker providers.

use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, ErrorDiagnostic, FlutterError,
    IdGenerator, time::Instant,
};

use super::{Ticker, TickerState};

static PROVIDER_SEQUENCE: IdGenerator = IdGenerator::new();
const SINGLE: &str = "SingleTickerProviderStateMixin";
const MULTIPLE: &str = "TickerProviderStateMixin";

/// Why the provider rejected an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickerProviderErrorKind {
    Disposed,
    SingleUse,
    ActiveTicker,
}

/// A provider failure with the original structured diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickerProviderError {
    kind: TickerProviderErrorKind,
    diagnostic: FlutterError,
}

impl TickerProviderError {
    #[must_use]
    pub const fn kind(&self) -> TickerProviderErrorKind {
        self.kind
    }

    #[must_use]
    pub const fn diagnostic(&self) -> &FlutterError {
        &self.diagnostic
    }

    fn with_diagnostics<const N: usize>(
        kind: TickerProviderErrorKind,
        diagnostics: [ErrorDiagnostic; N],
    ) -> Self {
        let diagnostic = FlutterError::try_from_parts(diagnostics)
            .expect("ticker provider diagnostics begin with a single summary");
        Self { kind, diagnostic }
    }
}

impl fmt::Display for TickerProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.diagnostic, f)
    }
}

impl std::error::Error for TickerProviderError {}

struct ProviderState {
    owner: &'static str,
    id: u64,
    single: bool,
    spent: Cell<bool>,
    disposed: Cell<bool>,
    muted: Cell<bool>,
    force_frames: Cell<bool>,
    tickers: RefCell<Vec<Weak<TickerState>>>,
}

/// The shared ticker policy of an owner. The provider observes tickers
/// weakly; only the caller or its animation controller owns each ticker.
///
/// Like Flutter's state mixins, a single provider can create one ticker
/// in its lifetime, and neither provider can be disposed with an active
/// ticker, including one which is currently muted.
#[derive(Clone)]
pub struct TickerProvider(Rc<ProviderState>);

impl TickerProvider {
    /// Creates a provider for one ticker over the whole owner's lifetime.
    #[must_use]
    pub fn single(owner_type: &'static str) -> Self {
        Self::new(owner_type, true)
    }

    /// Creates a provider for any number of tickers.
    #[must_use]
    pub fn multiple(owner_type: &'static str) -> Self {
        Self::new(owner_type, false)
    }

    /// Creates a single provider named from its owner's Rust type.
    /// The owner's display and debug implementations are never called.
    #[must_use]
    pub fn single_for<T: 'static>(_owner: &T) -> Self {
        Self::single(owner_type::<T>())
    }

    /// Creates a multi-ticker provider named from its owner's Rust type.
    #[must_use]
    pub fn multiple_for<T: 'static>(_owner: &T) -> Self {
        Self::multiple(owner_type::<T>())
    }

    fn new(owner: &'static str, single: bool) -> Self {
        Self(Rc::new(ProviderState {
            owner,
            id: PROVIDER_SEQUENCE.next(),
            single,
            spent: Cell::new(false),
            disposed: Cell::new(false),
            muted: Cell::new(false),
            force_frames: Cell::new(false),
            tickers: RefCell::new(Vec::new()),
        }))
    }

    /// Creates a ticker using this owner's current frame policy.
    pub fn create_ticker(
        &self,
        mut on_tick: impl FnMut(Duration) + 'static,
    ) -> Result<Ticker, TickerProviderError> {
        self.create_ticker_with_frame_time(move |_, elapsed| on_tick(elapsed))
    }

    /// Creates a ticker that receives both frame time and elapsed time.
    pub fn create_ticker_with_frame_time(
        &self,
        on_tick: impl FnMut(Instant, Duration) + 'static,
    ) -> Result<Ticker, TickerProviderError> {
        let state = &self.0;
        if state.disposed.get() {
            return Err(self.disposed_error());
        }
        if state.single && state.spent.get() {
            return Err(TickerProviderError::with_diagnostics(
                TickerProviderErrorKind::SingleUse,
                [
                    summary(format!(
                        "{} is a {SINGLE} but multiple tickers were created.",
                        state.owner,
                    )),
                    description(format!(
                        "A {SINGLE} can only be used as a TickerProvider once."
                    )),
                    hint(concat!(
                        "If a State is used for multiple AnimationController objects, or if it is passed to other ",
                        "objects and those objects might use it more than one time in total, then instead of ",
                        "mixing in a SingleTickerProviderStateMixin, use a regular TickerProviderStateMixin.",
                    )),
                ],
            ));
        }
        // Set the single-use guard before creating the ticker; memory
        // allocation observers can reenter application code.
        state.spent.set(true);
        let ticker = Ticker::with_frame_time(on_tick);
        if state.disposed.get() {
            return Err(self.disposed_error());
        }
        ticker.set_muted(state.muted.get());
        ticker.set_force_frames(state.force_frames.get());
        let mut tickers = state.tickers.borrow_mut();
        tickers.retain(|ticker| ticker.strong_count() != 0);
        tickers.push(Rc::downgrade(&ticker.state));
        Ok(ticker)
    }

    /// Applies the owner's TickerMode policy to live and future tickers.
    pub fn set_frame_policy(&self, muted: bool, force_frames: bool) {
        self.0.muted.set(muted);
        self.0.force_frames.set(force_frames);
        self.0.tickers.borrow_mut().retain(|weak| {
            let Some(ticker) = weak.upgrade() else {
                return false;
            };
            ticker.set_muted(muted);
            ticker.force_frames.set(force_frames);
            true
        });
    }

    /// The number of tickers still owned by the caller or its controllers.
    #[must_use]
    pub fn live_ticker_count(&self) -> usize {
        self.0
            .tickers
            .borrow()
            .iter()
            .filter(|ticker| ticker.strong_count() != 0)
            .count()
    }

    /// Closes this provider. A live active ticker causes an error without
    /// stopping it or shutting the provider; dispose its controller and retry.
    pub fn dispose(&self) -> Result<(), TickerProviderError> {
        if self.0.disposed.get() {
            return Err(self.disposed_error());
        }
        let active = self
            .0
            .tickers
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find(|ticker| ticker.active.get());
        if let Some(ticker) = active {
            return Err(self.active_error(&ticker));
        }
        self.0.disposed.set(true);
        self.0.tickers.borrow_mut().clear();
        Ok(())
    }

    fn disposed_error(&self) -> TickerProviderError {
        TickerProviderError::with_diagnostics(
            TickerProviderErrorKind::Disposed,
            [summary(format!(
                "{}'s ticker provider is already disposed.",
                self.0.owner
            ))],
        )
    }

    fn active_error(&self, ticker: &TickerState) -> TickerProviderError {
        let owner = self.0.owner;
        let identity = format!("{owner}#{:05x}", self.0.id & 0xfffff);
        let (mixin, status, requirement, ticker_type) = if self.0.single {
            (
                SINGLE,
                if ticker.muted.get() {
                    "ticker active but muted"
                } else {
                    "ticker active"
                }
                .into(),
                "The Ticker must be disposed",
                "Ticker",
            )
        } else {
            let count = self.live_ticker_count();
            (
                MULTIPLE,
                format!(
                    "tickers: tracking {count} ticker{}",
                    if count == 1 { "" } else { "s" }
                ),
                "All Tickers must be disposed",
                "_WidgetTicker",
            )
        };
        let ticker_name = format!("{ticker_type}(created by {identity})");
        let ticker_detail = ticker.describe_with_stack(&ticker_name);
        let property = DiagnosticsNode::property(
            &DiagnosticsProperty::new("The offending ticker was", Some(ticker_name))
                .description(&ticker_detail),
        )
        .with_runtime_type("DiagnosticsProperty<Ticker>");
        TickerProviderError::with_diagnostics(
            TickerProviderErrorKind::ActiveTicker,
            [
                summary(format!(
                    "{identity}({status}) was disposed with an active Ticker."
                )),
                description(format!(
                    "{owner} created a Ticker via its {mixin}, but at the time dispose() was called on the mixin, that Ticker was still active. {requirement} before calling super.dispose().",
                )),
                hint(concat!(
                    "Tickers used by AnimationControllers should be disposed by calling dispose() on the ",
                    "AnimationController itself. Otherwise, the ticker will leak.",
                )),
                description(format!("The offending ticker was:\n{ticker_detail}"))
                    .with_node(property),
            ],
        )
    }
}

fn owner_type<T: 'static>() -> &'static str {
    let qualified = std::any::type_name::<T>();
    let outer = qualified
        .split_once('<')
        .map_or(qualified, |(outer, _)| outer);
    outer.rsplit("::").next().unwrap_or(outer)
}

fn summary(text: impl Into<String>) -> ErrorDiagnostic {
    ErrorDiagnostic::new(text, DiagnosticLevel::Summary)
}
fn description(text: impl Into<String>) -> ErrorDiagnostic {
    ErrorDiagnostic::new(text, DiagnosticLevel::Info)
}
fn hint(text: impl Into<String>) -> ErrorDiagnostic {
    ErrorDiagnostic::new(text, DiagnosticLevel::Hint)
}

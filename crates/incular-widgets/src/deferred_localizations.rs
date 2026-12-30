//! Locale scopes whose catalogs are loaded on the UI task lane.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Locale, LocalizationCatalog};
use incular_core::{FlutterError, FlutterErrorDetails};

use crate::{
    BuildContext, Localizations, SizedBox, UiFuture, Widget, async_builders::UiFutureSubscription,
    internal::FirstFrameHold, tree::RetainedState,
};

type Catalog = Rc<dyn LocalizationCatalog>;

/// A UI-thread catalog load. Use `UiFuture::pending` when an embedding
/// application will complete the catalog from its own asynchronous work.
pub type LocalizationCatalogFuture = UiFuture<Catalog, String>;

type Loaded = (Locale, Catalog);
type LoadCallback = Rc<dyn Fn(&Locale)>;

/// A retained Localizations scope backed by an asynchronous catalog.
/// Before the first result it holds startup presentation and omits its
/// child. During replacement it keeps the last complete locale available.
#[derive(Clone)]
pub struct DeferredLocalizations {
    locale: Locale,
    catalog: LocalizationCatalogFuture,
    child: Widget,
    application_level: bool,
    on_loaded: Option<LoadCallback>,
}

impl Localizations {
    /// Creates a retained scope for a pending or already complete catalog.
    #[must_use]
    pub fn deferred(
        locale: Locale,
        catalog: LocalizationCatalogFuture,
        child: impl Into<Widget>,
    ) -> DeferredLocalizations {
        DeferredLocalizations {
            locale,
            catalog,
            child: child.into(),
            application_level: false,
            on_loaded: None,
        }
    }
}

impl DeferredLocalizations {
    /// Uses the catalog without a per-node accessibility locale override.
    #[must_use]
    pub fn application_level(mut self, enabled: bool) -> Self {
        self.application_level = enabled;
        self
    }

    /// Observes the accepted locale after it becomes current and before the
    /// scope releases its first-frame hold. Equal locales and stale loads are silent.
    #[must_use]
    pub fn on_locale_ready(mut self, callback: impl Fn(&Locale) + 'static) -> Self {
        self.on_loaded = Some(Rc::new(callback));
        self
    }
}

#[derive(Default)]
struct MountedLocalizations {
    source: RefCell<Option<(Locale, LocalizationCatalogFuture)>>,
    latest: RefCell<Option<Loaded>>,
    first_frame: RefCell<Option<FirstFrameHold>>,
    subscription: RefCell<Option<UiFutureSubscription<Catalog, String>>>,
    on_loaded: RefCell<Option<LoadCallback>>,
    application_locale: RefCell<Option<incular_platform::ApplicationLocale>>,
    generation: Cell<u64>,
}

impl RetainedState for MountedLocalizations {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.subscription.take();
        self.first_frame.take();
        self.on_loaded.take();
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl MountedLocalizations {
    fn observe(self: &Rc<Self>, config: &DeferredLocalizations, context: &BuildContext<'_>) {
        self.on_loaded.replace(config.on_loaded.clone());
        self.application_locale.replace(
            config
                .application_level
                .then(|| context.find::<incular_platform::ApplicationLocale>())
                .flatten(),
        );
        // Reading the outcome subscribes this mount to the original
        // completion signal, without causing an early layout or frame.
        let ready = config.catalog.outcome();
        if self
            .source
            .borrow()
            .as_ref()
            .is_some_and(|(locale, future)| *locale == config.locale && *future == config.catalog)
        {
            return;
        }

        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        self.subscription.take();
        self.source
            .replace(Some((config.locale.clone(), config.catalog.clone())));
        if let Some(result) = ready {
            self.accept(generation, config.locale.clone(), result);
            return;
        }

        if self.first_frame.borrow().is_none() {
            self.first_frame.replace(context.hold_first_frame());
        }
        let weak = Rc::downgrade(self);
        let locale = config.locale.clone();
        let subscription = config.catalog.listen_once(move |result| {
            if let Some(state) = weak.upgrade() {
                state.accept(generation, locale, result);
            }
        });
        self.subscription.replace(subscription);
    }

    fn accept(&self, generation: u64, locale: Locale, result: Result<Catalog, String>) {
        if self.generation.get() != generation {
            return;
        }
        self.subscription.take();
        let hold = self.first_frame.take();
        match result {
            Ok(catalog) => {
                let previous = self.latest.replace(Some((locale.clone(), catalog)));
                let changed = previous.as_ref().is_none_or(|(old, _)| old != &locale);
                if let Some(host) = self.application_locale.borrow().as_ref() {
                    host.publish(locale.clone());
                }
                let on_loaded = self.on_loaded.borrow().clone();
                if changed && let Some(on_loaded) = on_loaded {
                    on_loaded(&locale);
                }
            }
            Err(error) => {
                // Keep an already published locale and don't strand the
                // startup frame if loading fails or the reporter panics.
                FlutterError::report_error(
                    &FlutterErrorDetails::new(error).library("widgets localizations"),
                );
            }
        }
        drop(hold);
    }
}

impl From<DeferredLocalizations> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DeferredLocalizations) -> Self {
        Widget::mount_scoped_builder(
            |_| MountedLocalizations::default(),
            move |state, context| {
                state.observe(&value, context);
                let loaded = state.latest.borrow().clone();
                if let Some((locale, catalog)) = loaded {
                    Localizations::with_shared_catalog(locale, catalog, value.child.clone())
                        .application_level(value.application_level)
                        .into()
                } else {
                    SizedBox::shrink().into()
                }
            },
        )
    }
}

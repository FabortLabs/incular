//! Translated texts for a builder: which language to show, and loading the
//! ones that the program does not contain.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use incular_assets::AssetBundle;
use incular_config::{
    Locale, LocaleResolver, LocalizationCatalog, MessageLanguage, MessageSet, TextDirection,
};
use incular_core::{reactivity::DependencySource, time::Instant};
use incular_widgets::{Builder, DefaultAssetBundle, Localizations, Widget};

use crate::tasks::RuntimeSpawner;

/// How long a language that did not load is left alone.
const RETRY: Duration = Duration::from_secs(10);

/// A build that knows the languages of the user: the `cx` of
/// [`Application::new`](crate::Application::new) and the context of a
/// `Builder`.
pub trait TranslationContext {
    #[doc(hidden)]
    fn preferences(&self) -> Preferences;
    #[doc(hidden)]
    fn asset_bundle(&self) -> Arc<dyn AssetBundle>;
    /// The reading direction around the build, without following it.
    #[doc(hidden)]
    fn direction(&self) -> Option<TextDirection>;
}

impl TranslationContext for incular_widgets::BuildContext<'_> {
    fn preferences(&self) -> Preferences {
        Preferences {
            // `Localizations` and the application shells provide it.
            chosen: self.depend_on::<Locale>(),
            system: self.locales(),
        }
    }

    fn asset_bundle(&self) -> Arc<dyn AssetBundle> {
        DefaultAssetBundle::of(self)
    }

    fn direction(&self) -> Option<TextDirection> {
        self.find::<TextDirection>()
    }
}

impl TranslationContext for crate::BuildContext {
    fn preferences(&self) -> Preferences {
        Preferences {
            chosen: None,
            system: self.locales(),
        }
    }

    fn asset_bundle(&self) -> Arc<dyn AssetBundle> {
        incular_assets::root_asset_bundle()
    }

    fn direction(&self) -> Option<TextDirection> {
        None
    }
}

/// What decides the language of a build.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    /// The language of the application around the build.
    chosen: Option<Locale>,
    /// The languages of the user, best first.
    system: Vec<Locale>,
}

/// A language of the set, and the locale for its numbers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Wanted {
    language: usize,
    regional: Locale,
}

enum Language {
    Ready(Rc<MessageLanguage>),
    /// Until the application of this spawner closes.
    Loading(RuntimeSpawner),
    Failed(Instant),
}

/// What a thread knows about one set of texts.
#[derive(Default)]
struct Shelf {
    languages: HashMap<usize, Language>,
    /// Ready languages with the numbers of a region.
    regions: HashMap<Wanted, Rc<MessageLanguage>>,
    /// The last preferences and what they led to, to look each up once.
    resolved: VecDeque<(Preferences, Wanted)>,
    /// The language to show while another one loads.
    shown: usize,
    spawner: Option<RuntimeSpawner>,
    bundle: Option<Arc<dyn AssetBundle>>,
    /// Languages whose reading direction was reported.
    reported: HashSet<usize>,
    changes: DependencySource,
}

impl Shelf {
    /// Whether a language is neither here nor on its way, nor failed just now.
    fn is_idle(&self, language: usize) -> bool {
        match self.languages.get(&language) {
            None => true,
            Some(Language::Ready(_)) => false,
            Some(Language::Loading(spawner)) => !spawner.is_running(),
            Some(Language::Failed(at)) => at.elapsed() >= RETRY,
        }
    }
}

thread_local! {
    static SHELVES: RefCell<HashMap<*const MessageSet, Rc<RefCell<Shelf>>>> = RefCell::default();
    /// For `Localizations`, where the application has no catalog of its own.
    static NO_CATALOG: Rc<dyn LocalizationCatalog> = Rc::new(NoCatalog);
}

/// What the types of `translations!` do. Applications use those types.
#[derive(Clone, Copy, Debug)]
pub struct Translations(&'static MessageSet);

impl Translations {
    #[doc(hidden)]
    #[must_use]
    pub const fn new(set: &'static MessageSet) -> Self {
        Self(set)
    }

    fn shelf(self) -> Rc<RefCell<Shelf>> {
        SHELVES.with(|shelves| {
            let mut shelves = shelves.borrow_mut();
            shelves
                .entry(std::ptr::from_ref(self.0))
                .or_default()
                .clone()
        })
    }

    #[doc(hidden)]
    #[must_use]
    pub fn locales(self) -> Vec<Locale> {
        let languages = self.0.languages.iter();
        languages
            .map(|tag| tag.parse().expect("translations! checks language tags"))
            .collect()
    }

    /// The texts for a build, in the language of the user. While that loads,
    /// this gives the language before it, and builds again afterwards.
    #[doc(hidden)]
    #[must_use]
    pub fn of(self, context: &impl TranslationContext) -> Rc<MessageLanguage> {
        self.remember_spawner();
        let preferences = context.preferences();
        let wanted = self.resolve(&preferences);
        let texts = self.want(&wanted, || context.asset_bundle());
        if cfg!(debug_assertions)
            && preferences.chosen.is_none()
            && let Some(direction) = context.direction()
            && direction != LocaleResolver::text_direction(texts.locale())
            && self.shelf().borrow_mut().reported.insert(wanted.language)
        {
            tracing::warn!(
                language = %texts.locale(),
                ?direction,
                "texts have another reading direction than the page: put \
                 `localize(None, page)` of their type around the pages of the application"
            );
        }
        texts
    }

    /// The texts for a language outside of builds. One that has not loaded
    /// gives the first language.
    #[doc(hidden)]
    #[must_use]
    pub fn for_locale(self, locale: &Locale) -> Rc<MessageLanguage> {
        let wanted = self.resolve(&Preferences {
            chosen: Some(locale.clone()),
            system: Vec::new(),
        });
        self.ready_for(&wanted).unwrap_or_else(|| self.first())
    }

    /// Loads a language that is not here, also if that failed just now.
    #[doc(hidden)]
    pub fn load(self, locale: &Locale) {
        let language = self.0.resolve(std::slice::from_ref(locale));
        self.remember_spawner();
        let shelf = self.shelf();
        let mut known = shelf.borrow_mut();
        if matches!(known.languages.get(&language), Some(Language::Failed(_))) {
            known.languages.remove(&language);
        }
        let bundle = known.bundle.clone();
        let is_open = known
            .spawner
            .as_ref()
            .is_some_and(RuntimeSpawner::is_running);
        drop(known);
        if !is_open {
            tracing::warn!(
                language = self.0.languages[language],
                "nothing loads: `load` needs a running application, on its UI thread, that has \
                 shown one of these texts"
            );
        }
        if self.ready(language).is_none() {
            self.start(language, || {
                bundle.unwrap_or_else(incular_assets::root_asset_bundle)
            });
        }
    }

    /// Shows `child` in `locale`, or in the language around it or of the
    /// system. Reading direction and screen readers follow it.
    #[doc(hidden)]
    #[must_use]
    pub fn localize(self, locale: Option<Locale>, child: Widget) -> Widget {
        // This may be the only call that runs in a build of the application.
        self.remember_spawner();
        Builder::new(move |context| {
            let mut preferences = context.preferences();
            if locale.is_some() {
                preferences.chosen.clone_from(&locale);
            }
            let wanted = self.resolve(&preferences);
            let texts = self.want(&wanted, || context.asset_bundle());
            // With the region, so that dates below follow it too, unless that
            // names another of the languages.
            let region = std::slice::from_ref(&wanted.regional);
            let is_wanted = self.0.locale(wanted.language) == *texts.locale()
                && self.0.resolve(region) == wanted.language;
            let locale = if is_wanted {
                wanted.regional
            } else {
                texts.locale().clone()
            };
            // The texts of the framework still come from the catalog around.
            let outer = context.depend_on::<(Locale, Rc<dyn LocalizationCatalog>)>();
            let catalog = outer.map_or_else(|| NO_CATALOG.with(Rc::clone), |(_, outer)| outer);
            Localizations::with_shared_catalog(locale, catalog, child.clone()).into()
        })
        .into()
    }

    fn first(self) -> Rc<MessageLanguage> {
        self.ready(0).expect("the first language is embedded")
    }

    fn resolve(self, preferences: &Preferences) -> Wanted {
        let shelf = self.shelf();
        let known = shelf
            .borrow()
            .resolved
            .iter()
            .find_map(|(known, wanted)| (known == preferences).then(|| wanted.clone()));
        if let Some(wanted) = known {
            return wanted;
        }
        let Preferences { chosen, system } = preferences;
        let language = self
            .0
            .resolve(chosen.as_ref().map_or(system, std::slice::from_ref));
        let regions: Vec<_> = chosen.iter().chain(system).collect();
        let wanted = Wanted {
            language,
            regional: self.0.regional(language, &regions),
        };
        let resolved = &mut shelf.borrow_mut().resolved;
        resolved.push_front((preferences.clone(), wanted.clone()));
        resolved.truncate(8);
        wanted
    }

    /// The texts of a language that needs no loading, now or any more.
    fn ready(self, language: usize) -> Option<Rc<MessageLanguage>> {
        let shelf = self.shelf();
        let mut shelf = shelf.borrow_mut();
        match shelf.languages.get(&language) {
            Some(Language::Ready(texts)) => Some(texts.clone()),
            Some(_) => None,
            None => {
                let texts = Rc::new(self.0.embedded(language)?);
                shelf
                    .languages
                    .insert(language, Language::Ready(texts.clone()));
                Some(texts)
            }
        }
    }

    fn ready_for(self, wanted: &Wanted) -> Option<Rc<MessageLanguage>> {
        let texts = self.ready(wanted.language)?;
        if *texts.locale() == wanted.regional {
            return Some(texts);
        }
        let shelf = self.shelf();
        let regions = &mut shelf.borrow_mut().regions;
        let regional = regions
            .entry(wanted.clone())
            .or_insert_with(|| Rc::new(texts.with_region(wanted.regional.clone())));
        Some(regional.clone())
    }

    fn remember_spawner(self) {
        if let Some(spawner) = crate::reactive::current_spawner() {
            self.shelf().borrow_mut().spawner = Some(spawner);
        }
    }

    fn want(
        self,
        wanted: &Wanted,
        bundle: impl FnOnce() -> Arc<dyn AssetBundle>,
    ) -> Rc<MessageLanguage> {
        let shelf = self.shelf();
        if let Some(texts) = self.ready_for(wanted) {
            shelf.borrow_mut().shown = wanted.language;
            return texts;
        }
        // The end of the loading rebuilds the reader.
        let changes = shelf.borrow().changes.clone();
        changes.track();
        self.start(wanted.language, bundle);
        let shown = shelf.borrow().shown;
        self.ready(shown).unwrap_or_else(|| self.first())
    }

    /// Loads a language, unless it is on its way or nothing runs that could.
    fn start(self, language: usize, bundle: impl FnOnce() -> Arc<dyn AssetBundle>) {
        let shelf = self.shelf();
        let spawner = {
            let shelf = shelf.borrow();
            let spawner = shelf.spawner.clone();
            spawner.filter(|spawner| shelf.is_idle(language) && spawner.is_running())
        };
        let Some(spawner) = spawner else {
            return;
        };
        let bundle = bundle();
        {
            let mut shelf = shelf.borrow_mut();
            shelf.bundle = Some(bundle.clone());
            let loading = Language::Loading(spawner.clone());
            shelf.languages.insert(language, loading);
        }
        let set = self.0;
        spawner.spawn_into(read_language(set, language, bundle), move |result, _| {
            let texts = match result {
                Ok(result) => result,
                Err(failure) => Err(format!("{failure:?}")),
            };
            let loaded = match texts {
                Ok(texts) => {
                    let (texts, wrong) = set.loaded(language, texts);
                    if !wrong.is_empty() {
                        tracing::warn!(
                            language = set.languages[language],
                            messages = wrong.join(", "),
                            "a language loaded without some texts, which stay in the first \
                             language; ship the file that the program was compiled with"
                        );
                    }
                    Language::Ready(Rc::new(texts))
                }
                Err(error) => {
                    tracing::error!(
                        language = set.languages[language],
                        %error,
                        "a language did not load; the application needs an asset bundle with the \
                         folder of its languages, see `replace_root_asset_bundle`"
                    );
                    Language::Failed(Instant::now())
                }
            };
            let shelf = self.shelf();
            let changes = {
                let mut shelf = shelf.borrow_mut();
                shelf.languages.insert(language, loaded);
                shelf.changes.clone()
            };
            changes.notify();
        });
    }
}

async fn read_language(
    set: &'static MessageSet,
    language: usize,
    bundle: Arc<dyn AssetBundle>,
) -> Result<Texts, String> {
    let tag = set.languages[language];
    // The macro takes either name for a language that loads.
    let mut result = Err(String::new());
    for extension in ["arb", "json"] {
        let key = format!("{}/{tag}.{extension}", set.folder);
        let next = match bytes_of(&bundle, &key).await {
            Ok(bytes) => texts_of(&key, &bytes),
            Err(error) => Err(error),
        };
        match (next, &mut result) {
            (Ok(texts), _) => return Ok(texts),
            (Err(error), Err(first)) if first.is_empty() => *first = error,
            _ => {}
        }
    }
    // A debug build on the computer that compiled it needs no bundle.
    if let Some(source) = set.source {
        for extension in ["arb", "json"] {
            let path = format!("{source}/{tag}.{extension}");
            if let Ok(bytes) = std::fs::read(&path) {
                tracing::warn!(
                    path,
                    "a debug build read a language from its source; a release needs an asset \
                     bundle with the folder, see `replace_root_asset_bundle`"
                );
                return texts_of(&path, &bytes);
            }
        }
    }
    result
}

async fn bytes_of(bundle: &Arc<dyn AssetBundle>, key: &str) -> Result<Arc<[u8]>, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    bundle.load_async(
        key,
        Box::new(move |bytes| {
            // Nobody waits once the application has closed.
            let _ = sender.send(bytes);
        }),
    );
    receiver
        .await
        .map_err(|_| format!("the asset bundle gave no answer for {key}"))?
        .map_err(|error| error.to_string())
}

fn texts_of(name: &str, bytes: &[u8]) -> Result<Texts, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("{name}: {error}"))?;
    let mut texts = Vec::new();
    flatten(&value, "", &mut texts);
    Ok(texts)
}

type Texts = Vec<(String, String)>;

/// The texts by key. Keys with `@` hold notes for translators in ARB files.
fn flatten(value: &serde_json::Value, key: &str, texts: &mut Texts) {
    match value {
        serde_json::Value::String(text) => texts.push((key.to_owned(), text.clone())),
        serde_json::Value::Object(entries) => {
            for (name, value) in entries.iter().filter(|(name, _)| !name.starts_with('@')) {
                let key = if key.is_empty() {
                    name.clone()
                } else {
                    format!("{key}.{name}")
                };
                flatten(value, &key, texts);
            }
        }
        _ => {}
    }
}

/// A catalog without messages.
struct NoCatalog;

impl LocalizationCatalog for NoCatalog {
    fn supported_locales(&self) -> &[Locale] {
        &[]
    }

    fn message(&self, _: &Locale, _: &str) -> Option<&str> {
        None
    }
}

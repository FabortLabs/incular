//! Build-time inherited environment access.
//!
//! This module owns borrowed build context views and inherited descriptor values; retained dependency tracking remains owned by `WidgetTree`.

use super::*;

mod debug_checks;
pub use debug_checks::{
    debug_check_has_media_query, debug_check_has_table, debug_check_has_widgets_localizations,
};
pub(crate) use debug_checks::{missing_media_query, missing_widgets_localizations};
use incular_config::{
    Brightness, DisplayFeature, Formats, InputCapabilities, Locale, LocaleResolver,
    RuntimeEnvironment, TextDirection,
};
use incular_core::InheritedTable;

pub(super) struct MountedActionScope {
    pub(super) scope: Rc<incular_gestures::ErasedActionScope>,
    changed: incular_core::reactivity::DependencySource,
    _subscriptions: Vec<incular_gestures::ActionListenerSubscription>,
}

impl MountedActionScope {
    pub(super) fn new(scope: Rc<incular_gestures::ErasedActionScope>) -> Self {
        let changed = incular_core::reactivity::DependencySource::default();
        let subscriptions = scope.observe_changes(&changed);
        Self {
            scope,
            changed,
            _subscriptions: subscriptions,
        }
    }
}

#[derive(Clone)]
struct RuntimeEnvironmentSnapshot(RuntimeEnvironment);

#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeViewport(Size);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RuntimeTargetPlatform(pub(super) incular_config::TargetPlatform);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeScaleFactor(f64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeBrightness(Brightness);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RuntimeTextScale(pub(super) f32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RuntimeSafeInsets(pub(super) EdgeInsets);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeViewPadding(EdgeInsets);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeViewInsets(EdgeInsets);
#[derive(Clone, Debug, PartialEq)]
struct RuntimeLocales(Vec<Locale>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeReducedMotion(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeDisableAnimations(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeHighContrast(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeInputCapabilities(InputCapabilities);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeWindowFocused(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeWindowOccluded(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeSystemGestureInsets(EdgeInsets);
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryDisplayCornerRadii(Option<incular_config::DisplayCornerRadii>);
#[derive(Clone, Debug, PartialEq)]
struct RuntimeDisplayFeatures(Vec<DisplayFeature>);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeAlwaysUse24HourFormat(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeAccessibleNavigation(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeInvertColors(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeOnOffSwitchLabels(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeBoldText(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeSupportsAnnounce(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeNavigationMode(incular_config::NavigationMode);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeSupportsShowingSystemContextMenu(bool);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeLineHeightScaleFactorOverride(Option<f32>);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeLetterSpacingOverride(Option<f32>);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeWordSpacingOverride(Option<f32>);
#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeParagraphSpacingOverride(Option<f32>);

/// The platform's adjustments to a text style. Every text reads all of them,
/// so they are also published together: one dependency instead of four.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct RuntimeTextOverrides {
    pub(super) bold: bool,
    pub(super) line_height: Option<f32>,
    pub(super) letter_spacing: Option<f32>,
    pub(super) word_spacing: Option<f32>,
}

impl From<&RuntimeEnvironment> for RuntimeTextOverrides {
    fn from(environment: &RuntimeEnvironment) -> Self {
        Self {
            bold: environment.bold_text,
            line_height: environment.line_height_scale_factor_override,
            letter_spacing: environment.letter_spacing_override,
            word_spacing: environment.word_spacing_override,
        }
    }
}

/// Publishes the text adjustments of `next` if they differ from `previous`.
fn update_text_overrides(
    context: &DependencyContext,
    previous: &RuntimeEnvironment,
    next: &RuntimeEnvironment,
) {
    let overrides = RuntimeTextOverrides::from(next);
    if RuntimeTextOverrides::from(previous) != overrides {
        context.set(overrides);
    }
}

// Flutter's `MediaQuery.xOf` aspects. Each environment scope that installs a
// `RuntimeEnvironment` also installs one of these per field, so a reader
// depends only on the field it reads and is not invalidated by changes to the
// others. They are distinct from the `Runtime*` window values, so
// `BuildContext::viewport` keeps ignoring `MediaQuery` overrides.
#[derive(Clone, Copy)]
struct MediaQueryScope;
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryGestureSettings(incular_config::DeviceGestureSettings);

#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQuerySize(Size);
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryWidth(f32);
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryHeight(f32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaQueryOrientation(crate::Orientation);

fn orientation(size: Size) -> crate::Orientation {
    if size.width > size.height {
        crate::Orientation::Landscape
    } else {
        crate::Orientation::Portrait
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryDevicePixelRatio(f64);
#[derive(Clone, Copy, Debug)]
pub(crate) struct MediaQueryTextScale(pub(crate) incular_text::TextScaler);

impl PartialEq for MediaQueryTextScale {
    fn eq(&self, other: &Self) -> bool {
        // Equal scales can still describe different inherited policies,
        // such as a host at 1× and an explicit linear 1× override.
        self.0.kind() == other.0.kind() && self.0 == other.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaQueryPlatformBrightness(Brightness);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaQueryDisableAnimations(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaQueryReduceMotion(bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaQueryNavigationMode(incular_config::NavigationMode);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MediaQueryPadding(pub(super) EdgeInsets);
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryViewPadding(EdgeInsets);
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaQueryViewInsets(EdgeInsets);

macro_rules! media_query_aspects {
    ($($wrapper:ident from $field:ident),* $(,)?) => {
        /// Every separately observed aspect of `environment`, ready to be
        /// installed into the fresh environment of a `RuntimeEnvironment`
        /// scope. The values are immutable, so any number of scopes with an
        /// equal environment can share them.
        fn media_query_aspect_values(environment: &RuntimeEnvironment) -> InheritedTable {
            InheritedTable::new([
                (TypeId::of::<MediaQueryScope>(), Rc::new(MediaQueryScope) as Rc<dyn Any>),
                (TypeId::of::<MediaQueryWidth>(), Rc::new(MediaQueryWidth(environment.viewport.width))),
                (TypeId::of::<MediaQueryHeight>(), Rc::new(MediaQueryHeight(environment.viewport.height))),
                (
                    TypeId::of::<MediaQueryOrientation>(),
                    Rc::new(MediaQueryOrientation(orientation(environment.viewport))),
                ),
                (
                    TypeId::of::<MediaQueryTextScale>(),
                    Rc::new(MediaQueryTextScale(incular_text::TextScaler::linear(environment.text_scale))),
                ),
                (
                    TypeId::of::<MediaQueryDisableAnimations>(),
                    Rc::new(MediaQueryDisableAnimations(environment.animations_disabled())),
                ),
                (
                    TypeId::of::<RuntimeTextOverrides>(),
                    Rc::new(RuntimeTextOverrides::from(environment)),
                ),
                $(
                    (TypeId::of::<$wrapper>(), Rc::new($wrapper(environment.$field.clone()))),
                )*
            ])
        }

        /// Replaces only the aspects whose field changed between two snapshots.
        fn update_media_query_aspects(
            context: &DependencyContext,
            previous: &RuntimeEnvironment,
            next: &RuntimeEnvironment,
        ) {
            if previous.viewport.width != next.viewport.width {
                context.set_erased(TypeId::of::<MediaQueryWidth>(), Rc::new(MediaQueryWidth(next.viewport.width)));
            }
            if previous.viewport.height != next.viewport.height {
                context.set_erased(TypeId::of::<MediaQueryHeight>(), Rc::new(MediaQueryHeight(next.viewport.height)));
            }
            if orientation(previous.viewport) != orientation(next.viewport) {
                context.set_erased(TypeId::of::<MediaQueryOrientation>(), Rc::new(MediaQueryOrientation(orientation(next.viewport))));
            }
            if previous.text_scale != next.text_scale {
                context.set_erased(
                    TypeId::of::<MediaQueryTextScale>(),
                    Rc::new(MediaQueryTextScale(incular_text::TextScaler::linear(next.text_scale))),
                );
            }
            if previous.animations_disabled() != next.animations_disabled() {
                context.set_erased(
                    TypeId::of::<MediaQueryDisableAnimations>(),
                    Rc::new(MediaQueryDisableAnimations(next.animations_disabled())),
                );
            }
            update_text_overrides(context, previous, next);
            $(
                if previous.$field != next.$field {
                    context.set_erased(
                        TypeId::of::<$wrapper>(),
                        Rc::new($wrapper(next.$field.clone())),
                    );
                }
            )*
        }
    };
}

media_query_aspects! {
    MediaQuerySize from viewport,
    MediaQueryDevicePixelRatio from scale_factor,
    MediaQueryPlatformBrightness from brightness,
    MediaQueryReduceMotion from reduced_motion,
    MediaQueryNavigationMode from navigation_mode,
    MediaQueryPadding from safe_insets,
    MediaQueryViewPadding from view_padding,
    MediaQueryViewInsets from view_insets,
    RuntimeSafeInsets from safe_insets,
    RuntimeViewPadding from view_padding,
    RuntimeViewInsets from view_insets,
    RuntimeHighContrast from high_contrast,
    RuntimeSystemGestureInsets from system_gesture_insets,
    RuntimeDisplayFeatures from display_features,
    MediaQueryDisplayCornerRadii from display_corner_radii,
    MediaQueryGestureSettings from gesture_settings,
    RuntimeAlwaysUse24HourFormat from always_use_24_hour_format,
    RuntimeAccessibleNavigation from accessible_navigation,
    RuntimeInvertColors from invert_colors,
    RuntimeOnOffSwitchLabels from on_off_switch_labels,
    RuntimeBoldText from bold_text,
    RuntimeSupportsAnnounce from supports_announce,
    RuntimeNavigationMode from navigation_mode,
    RuntimeSupportsShowingSystemContextMenu from supports_showing_system_context_menu,
    RuntimeLineHeightScaleFactorOverride from line_height_scale_factor_override,
    RuntimeLetterSpacingOverride from letter_spacing_override,
    RuntimeWordSpacingOverride from word_spacing_override,
    RuntimeParagraphSpacingOverride from paragraph_spacing_override,
}

/// The implicit native view exposes the same inherited media data as a
/// View widget, without inserting an element or changing the root identity.
pub(super) fn publish_host_media_query(
    context: &DependencyContext,
    environment: Option<&RuntimeEnvironment>,
) {
    macro_rules! fields {
        ($($name:ident => $value:expr),+ $(,)?) => {
            if let Some(data) = environment {
                context.set(data.clone());
                $(context.set($name(($value)(data)));)+
            } else {
                context.remove::<RuntimeEnvironment>();
                $(context.remove::<$name>();)+
            }
        };
    }
    fields! {
        MediaQuerySize => |d: &RuntimeEnvironment| d.viewport,
        MediaQueryWidth => |d: &RuntimeEnvironment| d.viewport.width,
        MediaQueryHeight => |d: &RuntimeEnvironment| d.viewport.height,
        MediaQueryOrientation => |d: &RuntimeEnvironment| orientation(d.viewport),
        MediaQueryDevicePixelRatio => |d: &RuntimeEnvironment| d.scale_factor,
        MediaQueryTextScale => |d: &RuntimeEnvironment| incular_text::TextScaler::system(d.text_scale),
        MediaQueryPlatformBrightness => |d: &RuntimeEnvironment| d.brightness,
        MediaQueryDisableAnimations => |d: &RuntimeEnvironment| d.animations_disabled(),
        MediaQueryReduceMotion => |d: &RuntimeEnvironment| d.reduced_motion,
        MediaQueryNavigationMode => |d: &RuntimeEnvironment| d.navigation_mode,
        MediaQueryPadding => |d: &RuntimeEnvironment| d.safe_insets,
        MediaQueryViewPadding => |d: &RuntimeEnvironment| d.view_padding,
        MediaQueryViewInsets => |d: &RuntimeEnvironment| d.view_insets,
    }
}

/// The aspects last published for a `RuntimeEnvironment` scope. Sibling
/// scopes usually carry equal environments (every row of a padded list
/// removes the same padding), so mounting one more reuses these values.
#[derive(Default)]
pub(super) struct MediaQueryAspectCache(RefCell<Option<(RuntimeEnvironment, InheritedTable)>>);

impl MediaQueryAspectCache {
    fn values_for(&self, environment: &RuntimeEnvironment) -> InheritedTable {
        let mut cached = self.0.borrow_mut();
        if let Some((previous, values)) = &*cached
            && previous == environment
        {
            return values.clone();
        }
        let values = media_query_aspect_values(environment);
        *cached = Some((environment.clone(), values.clone()));
        values
    }
}

/// Provides `value` below an element's build and render consumers. They look
/// inherited values up in the same scopes unless something above provided to
/// only one of them, and then one new scope serves both.
pub(super) fn provide_to_both(
    build: &mut DependencyContext,
    render: &mut DependencyContext,
    kind: TypeId,
    value: Rc<dyn Any>,
) {
    if build.shares_environment_with(render) {
        *build = build.provide_erased(kind, value);
        *render = render.moved_to(build);
    } else {
        *build = build.provide_erased(kind, value.clone());
        *render = render.provide_erased(kind, value);
    }
}

/// The contexts to write to so that a value reaches the scopes of both
/// consumers of an element once.
pub(super) fn distinct_scopes<'a>(
    build: &'a DependencyContext,
    render: &'a DependencyContext,
) -> impl Iterator<Item = &'a DependencyContext> + Clone {
    std::iter::once(build).chain((!build.shares_environment_with(render)).then_some(render))
}

/// Installs separately observed fields of a runtime or Visibility scope into
/// the fresh build and render environments of the scope's element.
pub(super) fn install_scope_aspects(
    context: &DependencyContext,
    scope: &InheritedScopeValue,
    cache: &MediaQueryAspectCache,
) {
    if let Some(environment) = scope.value.downcast_ref::<RuntimeEnvironment>() {
        context.provide_table(&cache.values_for(environment));
    } else if let Some(scope) = scope.value.downcast_ref::<VisibilityScope>() {
        context.set_erased(
            TypeId::of::<VisibilityObservation>(),
            Rc::new(VisibilityObservation(scope.visible)),
        );
        context.set_erased(
            TypeId::of::<crate::environment::TickerModeScope>(),
            Rc::new(crate::environment::TickerModeScope::visibility(
                scope.ticks_enabled,
            )),
        );
    }
}

/// Publishes only the observed fields whose values actually changed.
pub(super) fn update_scope_aspects(
    context: &DependencyContext,
    previous: &InheritedScopeValue,
    next: &InheritedScopeValue,
) {
    if let (Some(previous), Some(next)) = (
        previous.value.downcast_ref::<RuntimeEnvironment>(),
        next.value.downcast_ref::<RuntimeEnvironment>(),
    ) {
        update_media_query_aspects(context, previous, next);
    } else if let (Some(previous), Some(next)) = (
        previous.value.downcast_ref::<VisibilityScope>(),
        next.value.downcast_ref::<VisibilityScope>(),
    ) {
        if previous.visible != next.visible {
            context.set_erased(
                TypeId::of::<VisibilityObservation>(),
                Rc::new(VisibilityObservation(next.visible)),
            );
        }
        if previous.ticks_enabled != next.ticks_enabled {
            context.set_erased(
                TypeId::of::<crate::environment::TickerModeScope>(),
                Rc::new(crate::environment::TickerModeScope::visibility(
                    next.ticks_enabled,
                )),
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct VisibilityScope {
    pub(super) visible: bool,
    pub(super) ticks_enabled: bool,
}

#[derive(Clone, Copy)]
pub(super) struct VisibilityObservation(pub(super) bool);

impl WidgetTree {
    /// Reads the mounted editor's effective platform menu capability, including
    /// an inherited MediaQuery override. A read-only field cannot use this route.
    #[doc(hidden)]
    pub fn system_context_menu_field_eligible(&self, id: ElementId) -> bool {
        let Some(element) = self.elements.get(id.0) else {
            return false;
        };
        matches!(element.widget.kind(), WidgetKind::TextField(spec) if spec.enabled && !spec.read_only)
            && element
                .build_context
                .read::<RuntimeSupportsShowingSystemContextMenu>()
                .is_some_and(|value| value.0)
    }

    /// Reads an application catalog message at a mounted element without
    /// introducing a retained build dependency.
    #[doc(hidden)]
    pub fn localized_text_at(&self, id: ElementId, key: &str) -> Option<String> {
        use incular_config::{Locale, LocaleResolver, LocalizationCatalog};

        let context = &self.elements.get(id.0)?.build_context;
        let scope = context.read_shared::<(Locale, Rc<dyn LocalizationCatalog>)>()?;
        LocaleResolver::resolve_message(std::slice::from_ref(&scope.0), scope.1.as_ref(), key)
            .map(|message| message.value.to_owned())
    }

    /// The application's translation of a text menu button at a mounted
    /// element: from the nearest [`Localizations`](crate::Localizations)
    /// catalog, else from [`WidgetsLocalizations`](crate::WidgetsLocalizations).
    /// It introduces no retained build dependency.
    #[doc(hidden)]
    #[must_use]
    pub fn context_menu_label_at(
        &self,
        id: ElementId,
        button: crate::ContextMenuButtonType,
    ) -> Option<String> {
        let keys = button.message_keys()?;
        keys.into_iter()
            .find_map(|key| self.localized_text_at(id, key))
            .or_else(|| {
                let widgets = self
                    .elements
                    .get(id.0)?
                    .build_context
                    .read_shared::<crate::WidgetsLocalizations>()?;
                keys.into_iter()
                    .find_map(|key| widgets.message(key))
                    .map(str::to_owned)
            })
    }
}

/// Nearest declared Focus/FocusScope boundary for build-time lookup.
#[derive(Clone)]
pub(crate) struct InheritedFocusNode(pub incular_gestures::FocusNode);

pub(crate) enum LayoutConfigurationFailure {
    Message {
        widget: &'static str,
        reason: &'static str,
    },
    Diagnostic(incular_core::FlutterError),
}

impl LayoutConfigurationFailure {
    pub(super) fn to_tree_error(&self) -> TreeError {
        match self {
            Self::Message { widget, reason } => TreeError::InvalidWidgetConfiguration {
                widget,
                reason: (*reason).to_owned(),
            },
            Self::Diagnostic(error) => TreeError::LayoutDiagnostics(error.clone()),
        }
    }
}

/// A borrowed view of the retained inherited environment for one live build
/// operation. The reference cannot escape the callback that receives it.
///
/// Copy the value needed for cleanup, not the context that supplied it.
/// For example, a build cannot save its context for ancestor lookups in
/// the retained value's destructor:
///
/// ```compile_fail,E0521
/// use std::cell::RefCell;
/// use incular_widgets::{BuildContext, SizedBox, Widget};
///
/// struct DisposeState(RefCell<Option<&'static BuildContext<'static>>>);
/// impl Drop for DisposeState {
///     fn drop(&mut self) {
///         if let Some(context) = self.0.get_mut().take() {
///             let _ = context.depend_on::<u32>();
///             let _ = context.inherited_provider::<u32>();
///             let _ = context.find_ancestor_widget(|_| true);
///             let _ = context.find_ancestor_state::<u32>();
///             let _ = context.find_ancestor_render_object(|_| true);
///             context.visit_ancestor_elements(|_, _| true);
///         }
///     }
/// }
///
/// let _widget = Widget::with_mounted_value(
///     || DisposeState(RefCell::default()),
///     |state, context| {
///         state.0.replace(Some(context)); // A build borrow cannot escape.
///         SizedBox::new().into()
///     },
/// );
/// ```
pub struct BuildContext<'a> {
    inner: &'a DependencyContext,
    location: Option<ContextLocation<'a>>,
    #[cfg(debug_assertions)]
    doing_build: bool,
}

#[derive(Clone, Copy)]
struct ContextLocation<'a> {
    tree: &'a WidgetTree,
    element: ElementId,
    in_layout_build: bool,
    raw_gesture_replacement: Option<&'a RefCell<Option<RawGestureLayoutReplacement>>>,
}

/// A borrowed context could not be recovered from a retained handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DisposableBuildContextError {
    /// The query supplied a different widget tree.
    #[error("the supplied widget tree does not own this build context")]
    WrongTree,
    /// The element no longer exists in its original tree.
    #[error("the build context's element is no longer mounted")]
    Unmounted,
}

/// A disposable, non-owning identity for one mounted build context.
///
/// The handle does not pin the element or its state after unmounting.
/// It stays on the UI thread, like the tree and its allocation observers.
#[derive(Debug)]
pub struct DisposableBuildContext {
    location: Option<(u64, ElementId)>,
    _ui_thread: std::marker::PhantomData<Rc<()>>,
    #[cfg(debug_assertions)]
    allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl DisposableBuildContext {
    fn new(tree: &WidgetTree, element: ElementId) -> Self {
        Self {
            location: Some((tree.tree_id(), element)),
            _ui_thread: std::marker::PhantomData,
            #[cfg(debug_assertions)]
            allocation: incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                "widgets",
                "DisposableBuildContext",
            ),
        }
    }

    /// Borrows the original element's context for this call only. The
    /// callback never runs for a stale or explicitly disposed handle.
    /// Explicit disposal yields `Ok(None)`; passing the wrong tree or
    /// finding a retired element yields a typed error.
    pub fn with_context<R>(
        &self,
        tree: &WidgetTree,
        inspect: impl FnOnce(&BuildContext<'_>) -> R,
    ) -> Result<Option<R>, DisposableBuildContextError> {
        let Some((owner, element)) = self.location else {
            return Ok(None);
        };
        if tree.tree_id() != owner {
            return Err(DisposableBuildContextError::WrongTree);
        }
        tree.with_element_context(element, inspect)
            .map(Some)
            .ok_or(DisposableBuildContextError::Unmounted)
    }

    /// Clears the handle and ends its tracked lifetime once. Dropping
    /// the handle without calling this also ends the tracked lifetime.
    pub fn dispose(&mut self) {
        self.location = None;
        #[cfg(debug_assertions)]
        drop(self.allocation.take());
    }

    #[must_use]
    pub const fn is_disposed(&self) -> bool {
        self.location.is_none()
    }
}

/// A layout-only recognizer replacement could not be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RawGestureLayoutError {
    /// The callback is not running as part of layout.
    #[error(
        "gesture recognizers can only be replaced during layout; otherwise rebuild the detector with new factories"
    )]
    OutsideLayout,
    /// The callback has no enclosing mounted raw gesture detector.
    #[error("the layout builder has no enclosing RawGestureDetector")]
    NoDetector,
}

thread_local! {
    static BUILDING_ELEMENT: Cell<Option<(ConsumerId, ElementId)>> = const { Cell::new(None) };
    #[cfg(debug_assertions)]
    static BUILDING_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
    #[cfg(debug_assertions)]
    static NEXT_BUILDING_EPOCH: Cell<u64> = const { Cell::new(0) };
}

/// Names the element whose callback runs until the guard drops.
pub(super) struct BuildingElement(
    Option<(ConsumerId, ElementId)>,
    #[cfg(debug_assertions)] Option<u64>,
);

impl BuildingElement {
    pub(super) fn enter(context: &DependencyContext, element: ElementId) -> Self {
        Self(
            BUILDING_ELEMENT.replace(Some((context.consumer_id(), element))),
            #[cfg(debug_assertions)]
            BUILDING_EPOCH.replace(None),
        )
    }

    #[cfg(debug_assertions)]
    pub(super) fn enter_builder(context: &DependencyContext, element: ElementId) -> Self {
        let guard = Self::enter(context, element);
        let next = NEXT_BUILDING_EPOCH.get().wrapping_add(1);
        NEXT_BUILDING_EPOCH.set(next);
        BUILDING_EPOCH.set(Some(next));
        guard
    }
}

impl Drop for BuildingElement {
    fn drop(&mut self) {
        BUILDING_ELEMENT.set(self.0);
        #[cfg(debug_assertions)]
        BUILDING_EPOCH.set(self.1);
    }
}

/// The element whose builder or dependency effect runs for `consumer`. None
/// while a render configuration is read, which can precede its element.
#[must_use]
pub fn building_element(consumer: ConsumerId) -> Option<ElementId> {
    BUILDING_ELEMENT
        .get()
        .and_then(|(building, element)| (building == consumer).then_some(element))
}

/// Actual nested builder evaluation, not a dependency effect or a nested
/// temporary context scope. Exists only in debug builds.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn building_epoch(consumer: ConsumerId) -> Option<(ElementId, u64)> {
    Some((building_element(consumer)?, BUILDING_EPOCH.get()?))
}

pub(super) struct RawGestureLayoutReplacement {
    pub(super) detector: ElementId,
    pub(super) factories: Vec<incular_gestures::ErasedGestureRecognizerFactory>,
}

pub(crate) type LayoutBuilderCallback = dyn for<'a> Fn(&BuildContext<'a>, Constraints) -> Widget;

impl<'a> BuildContext<'a> {
    pub(super) fn new(inner: &'a DependencyContext) -> Self {
        Self {
            inner,
            location: None,
            #[cfg(debug_assertions)]
            doing_build: false,
        }
    }

    pub(super) fn for_layout_builder(
        inner: &'a DependencyContext,
        tree: &'a WidgetTree,
        element: ElementId,
    ) -> Self {
        Self {
            inner,
            location: Some(ContextLocation {
                tree,
                element,
                in_layout_build: true,
                raw_gesture_replacement: None,
            }),
            #[cfg(debug_assertions)]
            doing_build: true,
        }
    }

    pub(super) fn with_raw_gesture_replacement(
        mut self,
        pending: &'a RefCell<Option<RawGestureLayoutReplacement>>,
    ) -> Self {
        if let Some(location) = &mut self.location {
            location.raw_gesture_replacement = Some(pending);
        }
        self
    }

    /// Temporarily replaces the nearest mounted raw detector's recognizers.
    /// Call this from a constraint-dependent layout builder. The last request
    /// in that callback applies before the frame is published, and a rebuild
    /// of the detector restores its declared factory map.
    pub fn replace_gesture_recognizers(
        &self,
        factories: impl IntoIterator<Item = incular_gestures::ErasedGestureRecognizerFactory>,
    ) -> Result<(), RawGestureLayoutError> {
        let pending = self
            .location
            .and_then(|location| location.raw_gesture_replacement)
            .ok_or(RawGestureLayoutError::OutsideLayout)?;
        let (detector, _) = self
            .find_ancestor(false, |widget| {
                matches!(widget.kind(), WidgetKind::RawInput { kind, .. }
                if matches!(kind.as_ref(), RawInputKind::RawGestureDetector { .. }))
            })
            .ok_or(RawGestureLayoutError::NoDetector)?;
        let mut ordered: Vec<incular_gestures::ErasedGestureRecognizerFactory> = Vec::new();
        for factory in factories {
            if let Some(index) = ordered
                .iter()
                .position(|old| old.type_id() == factory.type_id())
            {
                ordered[index] = factory;
            } else {
                ordered.push(factory);
            }
        }
        pending.replace(Some(RawGestureLayoutReplacement {
            detector,
            factories: ordered,
        }));
        Ok(())
    }

    pub(super) fn for_dependency_effect(
        inner: &'a DependencyContext,
        tree: &'a WidgetTree,
        element: ElementId,
    ) -> Self {
        Self {
            inner,
            location: Some(ContextLocation {
                tree,
                element,
                in_layout_build: true,
                raw_gesture_replacement: None,
            }),
            #[cfg(debug_assertions)]
            doing_build: false,
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn setter_build_location(
        &self,
    ) -> Option<super::build_invalidation::SetterBuildLocation> {
        let location = self.location?;
        Some(location.tree.build_invalidation.setter(location.element))
    }

    /// Captures the mounted identity, without keeping its context borrowed.
    /// Returns none when this context is not associated with an element.
    #[must_use]
    pub fn disposable_context(&self) -> Option<DisposableBuildContext> {
        let location = self.location?;
        Some(DisposableBuildContext::new(location.tree, location.element))
    }

    /// Whether this context is currently executing its widget build callback.
    /// Dependency effects and retained tree inspections report false.
    /// Always false in release builds.
    #[must_use]
    pub fn debug_doing_build(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.doing_build
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// The last measured size of a retained, globally keyed descendant.
    ///
    /// This is available only while a layout builder is running. It returns
    /// the previous measurement before the new child is reconciled, not a
    /// prediction from the current constraints. A missing or never-laid-out
    /// descendant yields `None`; a measured zero size is returned as such.
    /// This is a snapshot and does not register a dependency.
    #[must_use]
    pub fn previous_layout_size(&self, key: GlobalKey) -> Option<Size> {
        let location = self.location.filter(|location| location.in_layout_build)?;
        location
            .tree
            .previous_descendant_layout_size(location.element, key)
    }

    pub(super) fn for_element(tree: &'a WidgetTree, element: ElementId) -> Option<Self> {
        let inner = &tree.elements.get(element.0)?.build_context;
        Some(Self {
            inner,
            location: Some(ContextLocation {
                tree,
                element,
                in_layout_build: false,
                raw_gesture_replacement: None,
            }),
            #[cfg(debug_assertions)]
            doing_build: false,
        })
    }

    pub(crate) fn hold_first_frame(&self) -> Option<crate::internal::FirstFrameHold> {
        self.location?
            .tree
            .dependency_root
            .get::<crate::internal::FirstFrameDeferral>()
            .map(|host| host.hold())
    }

    pub(crate) fn focus_traversal_policy(&self) -> Option<crate::FocusTraversalPolicyData> {
        let location = self.location?;
        location.tree.focus_traversal_policy_of(location.element)
    }

    /// Visits still-mounted ancestors from nearest to farthest. Returning
    /// false stops the walk. This does not subscribe to ancestor changes.
    pub fn visit_ancestor_elements(&self, visitor: impl FnMut(ElementId, &Widget) -> bool) {
        self.visit_ancestors(false, visitor);
    }

    pub(crate) fn visit_ancestors(
        &self,
        bounded: bool,
        mut visitor: impl FnMut(ElementId, &Widget) -> bool,
    ) {
        let Some(ContextLocation { tree, element, .. }) = self.location else {
            return;
        };
        let mut parent = tree.parent(element);
        while let Some(id) = parent {
            let Some(ancestor) = tree.elements.get(id.0) else {
                break;
            };
            if !visitor(id, &ancestor.widget) || (bounded && ancestor.widget.is_lookup_boundary()) {
                break;
            }
            parent = ancestor.parent;
        }
    }

    /// Visits the current element's direct, still-mounted children in order.
    /// A layout builder sees its previous children until reconciliation.
    pub fn visit_child_elements(&self, visitor: impl FnMut(ElementId, &Widget)) {
        self.visit_children(false, visitor);
    }

    pub(crate) fn visit_children(
        &self,
        bounded: bool,
        mut visitor: impl FnMut(ElementId, &Widget),
    ) {
        let Some(ContextLocation { tree, element, .. }) = self.location else {
            return;
        };
        let Some(children) = tree.children(element) else {
            return;
        };
        for &id in children {
            let Some(child) = tree.elements.get(id.0) else {
                continue;
            };
            if !bounded || !child.widget.is_lookup_boundary() {
                visitor(id, &child.widget);
            }
        }
    }

    /// Finds the nearest ancestor matching the predicate without subscribing
    /// to any ancestor. Ordinary search traverses lookup boundaries.
    pub fn find_ancestor_widget(
        &self,
        matches: impl FnMut(&Widget) -> bool,
    ) -> Option<(ElementId, Widget)> {
        self.find_ancestor(false, matches)
    }

    pub(crate) fn find_ancestor(
        &self,
        bounded: bool,
        mut matches: impl FnMut(&Widget) -> bool,
    ) -> Option<(ElementId, Widget)> {
        let mut found = None;
        self.visit_ancestors(bounded, |id, widget| {
            if matches(widget) {
                found = Some((id, widget.clone()));
                false
            } else {
                true
            }
        });
        found
    }

    /// Finds the closest ancestor's application-owned state of this type.
    /// Scope values and not-yet-mounted state are not candidates.
    #[must_use]
    pub fn find_ancestor_state<T: Any>(&self) -> Option<crate::MountedState<T>> {
        self.find_state_ancestor(false, false)
    }

    /// Finds the furthest ancestor's application-owned state of this type.
    #[must_use]
    pub fn find_root_ancestor_state<T: Any>(&self) -> Option<crate::MountedState<T>> {
        self.find_state_ancestor(false, true)
    }

    pub(crate) fn find_state_ancestor<T: Any>(
        &self,
        bounded: bool,
        furthest: bool,
    ) -> Option<crate::MountedState<T>> {
        let mut found = None;
        self.visit_ancestors(bounded, |_, widget| {
            if let Some(state) = widget.mounted_state() {
                found = Some(state);
                furthest
            } else {
                true
            }
        });
        found
    }

    pub(crate) fn element(&self) -> Option<ElementId> {
        self.location.map(|location| location.element)
    }

    /// Finds this widget's effective live render object. Ordinary component
    /// builders and parent-data wrappers forward to their mounted child;
    /// constraint-dependent layout builders and explicit views own an
    /// effective render boundary.
    ///
    /// This is a snapshot, not a subscription. It never builds or lays out
    /// a child. If a transparent subtree has not materialized a child, or
    /// it is awaiting reattachment, this returns `None`.
    #[must_use]
    pub fn find_render_object(&self) -> Option<RenderObjectId> {
        let ContextLocation { tree, element, .. } = self.location?;
        tree.find_effective_render_object(element).ok().flatten()
    }

    /// Finds the nearest live render object on the ancestor element chain.
    /// The predicate can select a concrete kind without subscribing to it.
    pub fn find_ancestor_render_object(
        &self,
        matches: impl FnMut(&RenderKind) -> bool,
    ) -> Option<RenderObjectId> {
        self.find_render_ancestor(false, matches)
    }

    pub(crate) fn find_render_ancestor(
        &self,
        bounded: bool,
        mut matches: impl FnMut(&RenderKind) -> bool,
    ) -> Option<RenderObjectId> {
        let tree = self.location?.tree;
        let mut found = None;
        self.visit_ancestors(bounded, |id, _| {
            if let Some(render) = tree.render_id(id)
                && tree.render_object_kind(render).is_some_and(&mut matches)
            {
                found = Some(render);
                false
            } else {
                true
            }
        });
        found
    }

    pub(crate) fn render_world_transform(
        &self,
        render: RenderObjectId,
    ) -> Option<incular_core::Transform> {
        let tree = self.location?.tree;
        tree.renders.get(render.0)?;
        Some(tree.render_world_transform(render))
    }

    pub(crate) fn boundary_hides_render_ancestor(
        &self,
        mut matches: impl FnMut(&RenderKind) -> bool,
    ) -> bool {
        self.boundary_hides_ancestor(|id, _| {
            self.location.is_some_and(|location| {
                location.tree.render_id(id).is_some_and(|render| {
                    location
                        .tree
                        .render_object_kind(render)
                        .is_some_and(&mut matches)
                })
            })
        })
    }

    pub(crate) fn boundary_hides_ancestor(
        &self,
        mut matches: impl FnMut(ElementId, &Widget) -> bool,
    ) -> bool {
        if !cfg!(debug_assertions) {
            panic!("ancestor lookup diagnostic requires debug assertions");
        }
        let (mut crossed, mut hidden) = (false, false);
        self.visit_ancestor_elements(|id, widget| {
            if matches(id, widget) {
                hidden = crossed;
                false
            } else {
                crossed |= widget.is_lookup_boundary();
                true
            }
        });
        hidden
    }

    pub(crate) fn scrollable_state_for_owner(
        &self,
        owner: ElementId,
    ) -> Option<crate::scroll_aware_image_provider::ScrollableState> {
        use crate::scroll_aware_image_provider::ScrollableState;

        ScrollableState::for_viewport(self.location?.tree, owner, None)
    }

    pub(crate) fn visit_inherited_scopes<T: Any>(&self, visit: impl FnMut(&T, &dyn Fn()) -> bool) {
        self.inner.visit_inherited::<T>(visit);
    }

    pub(crate) fn inherited_dependency_consumer(&self) -> incular_core::ConsumerId {
        self.inner.inherited_dependency_consumer()
    }

    pub(crate) fn retain_inherited_source(
        &self,
        source: &incular_core::reactivity::DependencySource,
    ) {
        self.inner.retain_inherited_source(source);
    }

    pub(crate) fn consumer_id(&self) -> incular_core::ConsumerId {
        self.inner.consumer_id()
    }

    /// Reads the nearest inherited value and registers this element as a
    /// dependent of the exact retained scope that supplied it.
    #[must_use]
    pub fn depend_on<T: Any + Clone>(&self) -> Option<T> {
        self.inner.depend::<T>()
    }

    /// Reads the nearest inherited provider and its retained identity,
    /// without registering a dependency or respecting lookup-only fences.
    #[must_use]
    pub fn inherited_provider<T: Any>(&self) -> Option<crate::InheritedProvider<T>> {
        self.inner
            .inherited_provider()
            .map(crate::InheritedProvider::new)
    }

    /// Whether this context already observes this exact inherited provider.
    /// A provider lookup alone does not create a dependency. Equal values
    /// from another retained scope are not interchangeable.
    #[must_use]
    pub fn depends_on_provider<T: Any>(&self, provider: &crate::InheritedProvider<T>) -> bool {
        self.inner
            .observes_inherited_provider::<T>(provider.owner())
    }

    pub(crate) fn provider_below_lookup_boundary<T: Any>(
        &self,
    ) -> Option<crate::InheritedProvider<T>> {
        self.inner
            .inherited_provider_before::<T, crate::environment::LookupBoundaryScope>()
            .map(crate::InheritedProvider::new)
    }

    pub(crate) fn root_provider_below_lookup_boundary<T: Any>(
        &self,
    ) -> Option<crate::InheritedProvider<T>> {
        self.inner
            .root_inherited_provider_before::<T, crate::environment::LookupBoundaryScope>()
            .map(crate::InheritedProvider::new)
    }

    /// The widget associated with this borrowed mounted build location.
    #[must_use]
    pub fn current_widget(&self) -> Option<&Widget> {
        let location = self.location?;
        location
            .tree
            .elements
            .get(location.element.0)
            .map(|element| &element.widget)
    }

    pub(crate) fn page_storage_identifier(&self) -> Option<crate::PageStorageIdentifier> {
        let location = self.location?;
        self.find::<crate::PageStorageBucket>()?;
        location.tree.page_storage_identifier(location.element)
    }

    pub(crate) fn depend_below_lookup_boundary<T: Any + Clone>(&self) -> Option<T> {
        self.inner
            .depend_before::<T, crate::environment::LookupBoundaryScope>()
            .map(|value| (*value).clone())
    }

    /// Reads the nearest inherited value without creating an invalidation edge.
    #[must_use]
    pub fn find<T: Any + Clone>(&self) -> Option<T> {
        self.inner.read::<T>()
    }

    /// Reads the outermost inherited value of this type without
    /// registering a dependency. Explicit environment isolation still applies.
    #[must_use]
    pub fn find_outermost<T: Any + Clone>(&self) -> Option<T> {
        let mut result = None;
        self.inner.visit_inherited::<T>(|value, _| {
            result = Some(value.clone());
            true
        });
        result
    }

    /// Shared-ownership form of [`BuildContext::depend_on`].
    #[must_use]
    pub fn depend_on_shared<T: Any>(&self) -> Option<Rc<T>> {
        self.inner.depend_shared::<T>()
    }

    /// Shared-ownership form of [`BuildContext::find`].
    #[must_use]
    pub fn find_shared<T: Any>(&self) -> Option<Rc<T>> {
        self.inner.read_shared::<T>()
    }

    /// Finds the nearest action for this intent and rebuilds this consumer
    /// when the scope that owns it notifies dependents. A disabled action
    /// is still returned and still shadows an outer action.
    #[must_use]
    pub fn maybe_find_action<C: incular_gestures::CommandId>(
        &self,
        intent: &incular_gestures::Intent<C>,
    ) -> Option<incular_gestures::Action<C>> {
        let (action, owner) = self
            .inner
            .depend_mapped::<MountedActionScope, _>(|mounted| {
                let action = mounted.scope.action(intent)?;
                mounted.changed.track();
                Some((action, mounted.changed.id()))
            })?;
        let resolved = action.resolve_ancestor_overrides(&|visit| {
            let mut above_owner = false;
            self.inner
                .visit_inherited::<MountedActionScope>(|mounted, track| {
                    if !above_owner {
                        above_owner = mounted.changed.id() == owner;
                        return true;
                    }
                    // Register the map even if it does not yet contain this
                    // command: a replacement can insert another override.
                    track();
                    if mounted.scope.contains_action(intent) {
                        mounted.changed.track();
                    }
                    visit(&mounted.scope)
                });
        });
        Some(resolved.unwrap_or(action))
    }

    pub(crate) fn visibility(&self) -> bool {
        self.inner
            .all_retained_inherited::<VisibilityObservation>(|scope| scope.0)
    }

    pub(crate) fn ticker_mode_enabled(&self) -> bool {
        self.inner
            .all_inherited_filtered::<crate::environment::TickerModeScope, _>(|scope| scope.enabled)
    }

    pub(crate) fn ticker_mode_force_frames(&self) -> bool {
        !self
            .inner
            .all_inherited_filtered::<crate::environment::TickerModeScope, _>(|scope| {
                !scope.force_frames
            })
    }

    /// The window's operating-system sound service, when mounted in a runtime.
    #[must_use]
    pub fn system_sound(&self) -> Option<incular_platform::SystemSound> {
        self.find()
    }

    pub(crate) fn runtime_target_platform(&self) -> incular_config::TargetPlatform {
        self.inner
            .depend::<RuntimeTargetPlatform>()
            .map_or_else(incular_config::TargetPlatform::current, |value| value.0)
    }

    /// Size-dependent painter regions are only materialized for a live
    /// semantics owner. The epoch invalidates an old owner's cached regions
    /// even when demand was dropped and renewed without an intervening layout.
    pub(crate) fn painter_semantics_epoch(&self) -> Option<u64> {
        self.location?.tree.observe_painter_semantics_demand()
    }

    pub(crate) fn feedback_target(&self) -> Option<Rc<crate::feedback::FeedbackTarget>> {
        let ContextLocation { tree, element, .. } = self.location?;
        Some(
            tree.feedback_targets
                .bind(element, || tree.feedback_semantic_nodes(element)),
        )
    }

    pub(crate) fn haptic_feedback(&self) -> Option<super::HapticFeedbackSink> {
        self.find()
    }

    /// Current logical viewport from the native/runtime environment. This is
    /// independent of inherited `MediaQuery` overrides and subscribes only to
    /// viewport changes in the owning retained window.
    #[must_use]
    pub fn viewport(&self) -> Size {
        self.inner
            .depend::<RuntimeViewport>()
            .map_or(Size::ZERO, |value| value.0)
    }

    #[must_use]
    pub fn scale_factor(&self) -> f64 {
        self.inner
            .depend::<RuntimeScaleFactor>()
            .map_or(1.0, |value| value.0)
    }

    #[must_use]
    pub fn brightness(&self) -> Brightness {
        self.inner
            .depend::<RuntimeBrightness>()
            .map_or(Brightness::Light, |value| value.0)
    }

    #[must_use]
    pub fn text_scale(&self) -> f32 {
        self.inner
            .depend::<RuntimeTextScale>()
            .map_or(1.0, |value| value.0)
    }

    #[must_use]
    pub fn safe_insets(&self) -> EdgeInsets {
        self.inner
            .depend::<RuntimeSafeInsets>()
            .map_or(EdgeInsets::ZERO, |value| value.0)
    }

    #[must_use]
    pub fn view_padding(&self) -> EdgeInsets {
        self.inner
            .depend::<RuntimeViewPadding>()
            .map_or(EdgeInsets::ZERO, |value| value.0)
    }

    #[must_use]
    pub fn view_insets(&self) -> EdgeInsets {
        self.inner
            .depend::<RuntimeViewInsets>()
            .map_or(EdgeInsets::ZERO, |value| value.0)
    }

    #[must_use]
    pub fn locales(&self) -> Vec<Locale> {
        self.inner
            .depend::<RuntimeLocales>()
            .map_or_else(Vec::new, |value| value.0)
    }

    #[must_use]
    pub fn resolve_locale(&self, supported: &[Locale]) -> Option<Locale> {
        LocaleResolver::resolve(&self.locales(), supported)
    }

    /// The text direction supplied by the nearest ancestor
    /// [`Directionality`](crate::Directionality), or `None` when there is none
    /// (Flutter's `Directionality.maybeOf`).
    ///
    /// There is deliberately no implicit left-to-right default: a widget that
    /// needs a direction and finds none is a build error
    /// (`TreeError::MissingDirectionality`), as in Flutter.
    #[must_use]
    pub fn text_direction(&self) -> Option<TextDirection> {
        self.inner.depend::<TextDirection>()
    }

    #[must_use]
    pub fn reduced_motion(&self) -> bool {
        self.inner
            .depend::<RuntimeReducedMotion>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn high_contrast(&self) -> bool {
        self.inner
            .depend::<RuntimeHighContrast>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn input_capabilities(&self) -> InputCapabilities {
        self.inner
            .depend::<RuntimeInputCapabilities>()
            .map_or_else(InputCapabilities::default, |value| value.0)
    }

    #[must_use]
    pub fn window_focused(&self) -> bool {
        self.inner
            .depend::<RuntimeWindowFocused>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn window_occluded(&self) -> bool {
        self.inner
            .depend::<RuntimeWindowOccluded>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn system_gesture_insets(&self) -> EdgeInsets {
        self.inner
            .depend::<RuntimeSystemGestureInsets>()
            .map_or(EdgeInsets::ZERO, |value| value.0)
    }

    /// Flutter's `MediaQuery.displayFeaturesOf`: hinges, folds and cutouts
    /// in view coordinates. A [`DisplayFeatureSubScreen`](crate::DisplayFeatureSubScreen)
    /// keeps only those overlapping its sub-screen.
    ///
    /// Host support: the desktop and browser hosts report none, as
    /// Flutter's do, since neither platform exposes hinges or folds to a
    /// window. An Android host fills `RuntimeEnvironment::display_features`
    /// from Jetpack WindowManager in its own activity wiring, which is
    /// outside `incular-android`. Without them the list is empty and
    /// sub-screens span the whole view.
    #[must_use]
    pub fn display_features(&self) -> Vec<DisplayFeature> {
        self.inner
            .depend::<RuntimeDisplayFeatures>()
            .map_or_else(Vec::new, |value| value.0)
    }

    #[must_use]
    pub fn always_use_24_hour_format(&self) -> bool {
        self.inner
            .depend::<RuntimeAlwaysUse24HourFormat>()
            .is_some_and(|value| value.0)
    }

    /// Numbers, dates and times as the user writes them: in the language of
    /// the application around this build, or of the system, with the user's
    /// region and clock. The build follows all of these.
    #[must_use]
    pub fn formats(&self) -> Rc<Formats> {
        Formats::for_user(
            self.depend_on::<Locale>(),
            &self.locales(),
            self.always_use_24_hour_format(),
        )
    }

    #[must_use]
    pub fn accessible_navigation(&self) -> bool {
        self.inner
            .depend::<RuntimeAccessibleNavigation>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn invert_colors(&self) -> bool {
        self.inner
            .depend::<RuntimeInvertColors>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn on_off_switch_labels(&self) -> bool {
        self.inner
            .depend::<RuntimeOnOffSwitchLabels>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn bold_text(&self) -> bool {
        self.inner
            .depend::<RuntimeBoldText>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn supports_announce(&self) -> bool {
        self.inner
            .depend::<RuntimeSupportsAnnounce>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn navigation_mode(&self) -> incular_config::NavigationMode {
        self.inner
            .depend::<RuntimeNavigationMode>()
            .map_or(incular_config::NavigationMode::Traditional, |value| value.0)
    }

    #[must_use]
    pub fn supports_showing_system_context_menu(&self) -> bool {
        self.inner
            .depend::<RuntimeSupportsShowingSystemContextMenu>()
            .is_some_and(|value| value.0)
    }

    #[must_use]
    pub fn line_height_scale_factor_override(&self) -> Option<f32> {
        self.inner
            .depend::<RuntimeLineHeightScaleFactorOverride>()
            .and_then(|value| value.0)
    }

    #[must_use]
    pub fn letter_spacing_override(&self) -> Option<f32> {
        self.inner
            .depend::<RuntimeLetterSpacingOverride>()
            .and_then(|value| value.0)
    }

    #[must_use]
    pub fn word_spacing_override(&self) -> Option<f32> {
        self.inner
            .depend::<RuntimeWordSpacingOverride>()
            .and_then(|value| value.0)
    }

    #[must_use]
    pub fn paragraph_spacing_override(&self) -> Option<f32> {
        self.inner
            .depend::<RuntimeParagraphSpacingOverride>()
            .and_then(|value| value.0)
    }

    /// Reads the scoped disable-animations preference, or the window's own
    /// outside any MediaQuery. Reduced motion alone does not disable
    /// animations on a platform that tells the two apart, such as iOS.
    #[must_use]
    pub fn disable_animations(&self) -> bool {
        self.media_query_disable_animations().unwrap_or_else(|| {
            self.inner
                .depend::<RuntimeDisableAnimations>()
                .is_some_and(|value| value.0)
        })
    }

    pub(crate) fn host_view_environment(&self) -> RuntimeEnvironment {
        self.depend_on::<RuntimeEnvironmentSnapshot>()
            .map(|snapshot| snapshot.0)
            .unwrap_or_default()
    }

    /// Reads a complete snapshot for hosts that override only a subset of
    /// the inherited MediaQuery data.
    pub(crate) fn effective_media_query(&self) -> RuntimeEnvironment {
        self.depend_on::<RuntimeEnvironment>().unwrap_or_else(|| {
            self.depend_on::<RuntimeEnvironmentSnapshot>()
                .map(|snapshot| snapshot.0)
                .unwrap_or_default()
        })
    }

    /// Flutter's `MediaQuery.sizeOf`: the size of the nearest
    /// [`MediaQuery`](crate::MediaQuery) (or application view) scope. Depends
    /// only on the size aspect, so other environment changes do not rebuild
    /// the reader. `None` outside any environment scope.
    #[must_use]
    pub fn media_query_size(&self) -> Option<Size> {
        self.inner.depend::<MediaQuerySize>().map(|value| value.0)
    }

    #[must_use]
    pub fn media_query_width(&self) -> Option<f32> {
        self.inner.depend::<MediaQueryWidth>().map(|value| value.0)
    }

    #[must_use]
    pub fn media_query_height(&self) -> Option<f32> {
        self.inner.depend::<MediaQueryHeight>().map(|value| value.0)
    }

    #[must_use]
    pub fn media_query_orientation(&self) -> Option<crate::Orientation> {
        self.inner
            .depend::<MediaQueryOrientation>()
            .map(|value| value.0)
    }

    /// Flutter's `MediaQuery.devicePixelRatioOf`, aspect-scoped like
    /// [`Self::media_query_size`].
    #[must_use]
    pub fn media_query_device_pixel_ratio(&self) -> Option<f64> {
        self.inner
            .depend::<MediaQueryDevicePixelRatio>()
            .map(|value| value.0)
    }

    /// Flutter's `MediaQuery.textScalerOf` (as a scale factor), aspect-scoped.
    #[must_use]
    pub fn media_query_text_scale(&self) -> Option<f32> {
        self.inner
            .depend::<MediaQueryTextScale>()
            .map(|value| value.0.factor())
    }

    pub(crate) fn effective_text_scaler(&self) -> incular_text::TextScaler {
        super::rendering::environment_text_scaler(self.inner)
    }

    /// Flutter's `MediaQuery.platformBrightnessOf`, aspect-scoped.
    #[must_use]
    pub fn media_query_platform_brightness(&self) -> Option<Brightness> {
        self.inner
            .depend::<MediaQueryPlatformBrightness>()
            .map(|value| value.0)
    }

    /// Flutter's scoped `MediaQuery.disableAnimationsOf`. The window's
    /// native preference remains available separately via `reduced_motion`.
    #[must_use]
    pub fn media_query_disable_animations(&self) -> Option<bool> {
        self.inner
            .depend::<MediaQueryDisableAnimations>()
            .map(|value| value.0)
    }

    pub(crate) fn has_media_query_scope(&self) -> bool {
        self.inner.depend::<MediaQueryScope>().is_some()
    }

    pub(crate) fn media_query_gesture_settings(
        &self,
    ) -> Option<incular_config::DeviceGestureSettings> {
        self.inner
            .depend::<MediaQueryGestureSettings>()
            .map(|settings| settings.0)
    }

    pub(crate) fn media_query_text_scaler(&self) -> Option<incular_text::TextScaler> {
        self.inner
            .depend::<MediaQueryTextScale>()
            .map(|scaler| scaler.0)
    }

    pub(crate) fn media_query_reduce_motion(&self) -> Option<bool> {
        self.inner
            .depend::<MediaQueryReduceMotion>()
            .map(|value| value.0)
    }

    pub(crate) fn media_query_display_corner_radii(
        &self,
    ) -> Option<Option<incular_config::DisplayCornerRadii>> {
        self.inner
            .depend::<MediaQueryDisplayCornerRadii>()
            .map(|radii| radii.0)
    }

    /// Scoped navigation behavior, independent of other media fields.
    #[must_use]
    pub fn media_query_navigation_mode(&self) -> Option<incular_config::NavigationMode> {
        self.inner
            .depend::<MediaQueryNavigationMode>()
            .map(|value| value.0)
    }

    /// Flutter's `MediaQuery.paddingOf`, aspect-scoped.
    #[must_use]
    pub fn media_query_padding(&self) -> Option<EdgeInsets> {
        self.inner
            .depend::<MediaQueryPadding>()
            .map(|value| value.0)
    }

    /// Flutter's `MediaQuery.viewPaddingOf`, aspect-scoped.
    #[must_use]
    pub fn media_query_view_padding(&self) -> Option<EdgeInsets> {
        self.inner
            .depend::<MediaQueryViewPadding>()
            .map(|value| value.0)
    }

    /// Flutter's `MediaQuery.viewInsetsOf`, aspect-scoped.
    #[must_use]
    pub fn media_query_view_insets(&self) -> Option<EdgeInsets> {
        self.inner
            .depend::<MediaQueryViewInsets>()
            .map(|value| value.0)
    }
}

pub(super) fn install_runtime_environment(
    context: &DependencyContext,
    environment: &RuntimeEnvironment,
) {
    // Flutter's controllers read `disableAnimations` from the platform's
    // accessibility features, never `reduceMotion`.
    incular_animation::set_disable_animations(environment.animations_disabled());
    context.set_erased(
        TypeId::of::<RuntimeEnvironmentSnapshot>(),
        Rc::new(RuntimeEnvironmentSnapshot(environment.clone())),
    );
    context.set_erased(
        TypeId::of::<RuntimeViewport>(),
        Rc::new(RuntimeViewport(environment.viewport)),
    );
    context.set_erased(
        TypeId::of::<RuntimeScaleFactor>(),
        Rc::new(RuntimeScaleFactor(environment.scale_factor)),
    );
    context.set_erased(
        TypeId::of::<RuntimeBrightness>(),
        Rc::new(RuntimeBrightness(environment.brightness)),
    );
    context.set_erased(
        TypeId::of::<RuntimeTextScale>(),
        Rc::new(RuntimeTextScale(environment.text_scale)),
    );
    context.set_erased(
        TypeId::of::<RuntimeSafeInsets>(),
        Rc::new(RuntimeSafeInsets(environment.safe_insets)),
    );
    context.set_erased(
        TypeId::of::<RuntimeViewPadding>(),
        Rc::new(RuntimeViewPadding(environment.view_padding)),
    );
    context.set_erased(
        TypeId::of::<RuntimeViewInsets>(),
        Rc::new(RuntimeViewInsets(environment.view_insets)),
    );
    context.set_erased(
        TypeId::of::<RuntimeLocales>(),
        Rc::new(RuntimeLocales(environment.locales.clone())),
    );
    context.set_erased(
        TypeId::of::<RuntimeReducedMotion>(),
        Rc::new(RuntimeReducedMotion(environment.reduced_motion)),
    );
    context.set_erased(
        TypeId::of::<RuntimeDisableAnimations>(),
        Rc::new(RuntimeDisableAnimations(environment.animations_disabled())),
    );
    context.set_erased(
        TypeId::of::<RuntimeHighContrast>(),
        Rc::new(RuntimeHighContrast(environment.high_contrast)),
    );
    context.set_erased(
        TypeId::of::<RuntimeInputCapabilities>(),
        Rc::new(RuntimeInputCapabilities(environment.input)),
    );
    context.set_erased(
        TypeId::of::<RuntimeWindowFocused>(),
        Rc::new(RuntimeWindowFocused(environment.window_focused)),
    );
    context.set_erased(
        TypeId::of::<RuntimeWindowOccluded>(),
        Rc::new(RuntimeWindowOccluded(environment.window_occluded)),
    );
    context.set_erased(
        TypeId::of::<RuntimeSystemGestureInsets>(),
        Rc::new(RuntimeSystemGestureInsets(
            environment.system_gesture_insets,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeDisplayFeatures>(),
        Rc::new(RuntimeDisplayFeatures(environment.display_features.clone())),
    );
    context.set_erased(
        TypeId::of::<RuntimeAlwaysUse24HourFormat>(),
        Rc::new(RuntimeAlwaysUse24HourFormat(
            environment.always_use_24_hour_format,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeAccessibleNavigation>(),
        Rc::new(RuntimeAccessibleNavigation(
            environment.accessible_navigation,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeInvertColors>(),
        Rc::new(RuntimeInvertColors(environment.invert_colors)),
    );
    context.set_erased(
        TypeId::of::<RuntimeOnOffSwitchLabels>(),
        Rc::new(RuntimeOnOffSwitchLabels(environment.on_off_switch_labels)),
    );
    context.set_erased(
        TypeId::of::<RuntimeBoldText>(),
        Rc::new(RuntimeBoldText(environment.bold_text)),
    );
    context.set_erased(
        TypeId::of::<RuntimeSupportsAnnounce>(),
        Rc::new(RuntimeSupportsAnnounce(environment.supports_announce)),
    );
    context.set_erased(
        TypeId::of::<RuntimeNavigationMode>(),
        Rc::new(RuntimeNavigationMode(environment.navigation_mode)),
    );
    context.set_erased(
        TypeId::of::<RuntimeSupportsShowingSystemContextMenu>(),
        Rc::new(RuntimeSupportsShowingSystemContextMenu(
            environment.supports_showing_system_context_menu,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeLineHeightScaleFactorOverride>(),
        Rc::new(RuntimeLineHeightScaleFactorOverride(
            environment.line_height_scale_factor_override,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeLetterSpacingOverride>(),
        Rc::new(RuntimeLetterSpacingOverride(
            environment.letter_spacing_override,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeWordSpacingOverride>(),
        Rc::new(RuntimeWordSpacingOverride(
            environment.word_spacing_override,
        )),
    );
    context.set_erased(
        TypeId::of::<RuntimeParagraphSpacingOverride>(),
        Rc::new(RuntimeParagraphSpacingOverride(
            environment.paragraph_spacing_override,
        )),
    );
    context.set(RuntimeTextOverrides::from(environment));
}

pub(super) fn update_runtime_environment(
    context: &DependencyContext,
    previous: &RuntimeEnvironment,
    next: &RuntimeEnvironment,
) {
    macro_rules! replace_if_changed {
        ($field:ident, $wrapper:ident) => {
            if previous.$field != next.$field {
                context.set_erased(
                    TypeId::of::<$wrapper>(),
                    Rc::new($wrapper(next.$field.clone())),
                );
            }
        };
    }

    if previous != next {
        context.set_erased(
            TypeId::of::<RuntimeEnvironmentSnapshot>(),
            Rc::new(RuntimeEnvironmentSnapshot(next.clone())),
        );
        if context.contains::<RuntimeEnvironment>() {
            publish_host_media_query(context, Some(next));
        }
    }
    replace_if_changed!(viewport, RuntimeViewport);
    replace_if_changed!(scale_factor, RuntimeScaleFactor);
    replace_if_changed!(brightness, RuntimeBrightness);
    replace_if_changed!(text_scale, RuntimeTextScale);
    replace_if_changed!(safe_insets, RuntimeSafeInsets);
    replace_if_changed!(view_padding, RuntimeViewPadding);
    replace_if_changed!(view_insets, RuntimeViewInsets);
    replace_if_changed!(locales, RuntimeLocales);
    replace_if_changed!(reduced_motion, RuntimeReducedMotion);
    let animations_disabled = next.animations_disabled();
    if previous.animations_disabled() != animations_disabled {
        incular_animation::set_disable_animations(animations_disabled);
        context.set_erased(
            TypeId::of::<RuntimeDisableAnimations>(),
            Rc::new(RuntimeDisableAnimations(animations_disabled)),
        );
    }
    replace_if_changed!(high_contrast, RuntimeHighContrast);
    replace_if_changed!(input, RuntimeInputCapabilities);
    replace_if_changed!(window_focused, RuntimeWindowFocused);
    replace_if_changed!(window_occluded, RuntimeWindowOccluded);
    replace_if_changed!(system_gesture_insets, RuntimeSystemGestureInsets);
    replace_if_changed!(display_features, RuntimeDisplayFeatures);
    replace_if_changed!(always_use_24_hour_format, RuntimeAlwaysUse24HourFormat);
    replace_if_changed!(accessible_navigation, RuntimeAccessibleNavigation);
    replace_if_changed!(invert_colors, RuntimeInvertColors);
    replace_if_changed!(on_off_switch_labels, RuntimeOnOffSwitchLabels);
    replace_if_changed!(bold_text, RuntimeBoldText);
    replace_if_changed!(supports_announce, RuntimeSupportsAnnounce);
    replace_if_changed!(navigation_mode, RuntimeNavigationMode);
    replace_if_changed!(
        supports_showing_system_context_menu,
        RuntimeSupportsShowingSystemContextMenu
    );
    replace_if_changed!(
        line_height_scale_factor_override,
        RuntimeLineHeightScaleFactorOverride
    );
    replace_if_changed!(letter_spacing_override, RuntimeLetterSpacingOverride);
    replace_if_changed!(word_spacing_override, RuntimeWordSpacingOverride);
    replace_if_changed!(paragraph_spacing_override, RuntimeParagraphSpacingOverride);
    update_text_overrides(context, previous, next);
}

/// Which of an element's inherited values an update replaces, and which of
/// those its readers hear about. Bit `n` is for the `n`th value.
#[derive(Clone, Copy, Default)]
pub(super) struct ScopeChanges {
    pub(super) replaced: u8,
    pub(super) notifies: u8,
}

/// Which replacement of a published value its readers hear about. The
/// framework's own scopes need no state for that, so they allocate none.
#[derive(Clone)]
enum UpdateCondition {
    Always,
    /// Whether the previous value differs from the next one.
    Differs(fn(&dyn Any, &dyn Any) -> bool),
    Custom(Rc<CustomCondition>),
}

/// Behind one thin pointer, which keeps a widget's kind small.
struct CustomCondition(Box<Comparison>);

type Comparison = dyn Fn(&dyn Any, &dyn Any) -> bool;

#[derive(Clone)]
#[doc(hidden)]
pub struct InheritedScopeValue {
    pub(crate) value: Rc<dyn Any>,
    pub(crate) drag_feedback: Option<crate::DragFeedbackHost>,
    pub(crate) theme_capture: Option<&'static crate::inherited_data::ThemeCapture>,
    update_condition: UpdateCondition,
    /// Another value the same element publishes, of a type of its own.
    also: Option<Rc<InheritedScopeValue>>,
}

impl InheritedScopeValue {
    /// Publishes `other` from the same element, which costs no element, render
    /// object or layer of its own. The values must differ in type.
    pub(crate) fn also(mut self, other: Self) -> Self {
        debug_assert!(self.also.is_none(), "chain the values from the inside out");
        self.also = Some(Rc::new(other));
        debug_assert!(
            self.values()
                .skip(1)
                .all(|value| value.value_type() != self.value_type()),
            "one element publishes one value of a type"
        );
        self
    }

    /// Makes the value eligible for [`crate::InheritedTheme::capture`].
    pub(crate) const fn captured_by(
        mut self,
        capture: &'static crate::inherited_data::ThemeCapture,
    ) -> Self {
        self.theme_capture = Some(capture);
        self
    }

    /// The value of type `T` the element publishes, if it does.
    pub(crate) fn shared_value<T: Any>(&self) -> Option<Rc<T>> {
        self.values()
            .find_map(|value| value.value.clone().downcast().ok())
    }

    /// Every value the element publishes, this one first.
    pub(crate) fn values(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |value| value.also.as_deref())
    }

    /// Whether both publish values of the same types.
    pub(super) fn publishes_like(&self, other: &Self) -> bool {
        self.values()
            .map(Self::value_type)
            .eq(other.values().map(Self::value_type))
    }

    /// How this scope differs from the `previous` one, which published the
    /// same types.
    pub(super) fn changes_from(&self, previous: &Self) -> ScopeChanges {
        let mut changes = ScopeChanges::default();
        for (index, (new, old)) in self.values().zip(previous.values()).enumerate() {
            if !Rc::ptr_eq(&new.value, &old.value) {
                changes.replaced |= 1 << index;
                if new.notifies_from(old) {
                    changes.notifies |= 1 << index;
                }
            }
        }
        changes
    }

    /// The payload's own type. Dispatches through the `dyn Any` vtable;
    /// calling `type_id` on the `Rc` itself would name `Rc<dyn Any>`.
    pub(super) fn value_type(&self) -> TypeId {
        (*self.value).type_id()
    }

    pub(super) fn new<T: Any>(value: T) -> Self {
        Self::from_shared(Rc::new(value))
    }

    pub(crate) fn with_notification<T: Any>(
        value: T,
        should_notify: impl Fn(&T, &T) -> bool + 'static,
    ) -> Self {
        let mut scope = Self::new(value);
        let condition = move |previous: &dyn Any, next: &dyn Any| {
            should_notify(
                previous
                    .downcast_ref::<T>()
                    .expect("matching previous inherited type"),
                next.downcast_ref::<T>()
                    .expect("matching replacement inherited type"),
            )
        };
        scope.update_condition =
            UpdateCondition::Custom(Rc::new(CustomCondition(Box::new(condition))));
        scope
    }

    /// Tells the readers of the previous value only about a different one.
    pub(crate) fn from_comparable<T: Any + PartialEq>(value: Rc<T>) -> Self {
        Self::compared_with(value, |previous, next| {
            previous.downcast_ref::<T>() != next.downcast_ref::<T>()
        })
    }

    /// Tells the readers of the previous value about one that `differs`.
    pub(crate) fn compared_with<T: Any>(
        value: Rc<T>,
        differs: fn(&dyn Any, &dyn Any) -> bool,
    ) -> Self {
        let mut scope = Self::from_shared(value);
        scope.update_condition = UpdateCondition::Differs(differs);
        scope
    }

    fn notifies_from(&self, previous: &Self) -> bool {
        let (previous, next) = (previous.value.as_ref(), self.value.as_ref());
        match &self.update_condition {
            UpdateCondition::Always => true,
            UpdateCondition::Differs(differs) => differs(previous, next),
            UpdateCondition::Custom(condition) => (condition.0)(previous, next),
        }
    }

    pub(crate) fn from_shared<T: Any>(value: Rc<T>) -> Self {
        Self {
            value,
            drag_feedback: None,
            theme_capture: None,
            update_condition: UpdateCondition::Always,
            also: None,
        }
    }
}

//! Ambient configuration and inherited environment widgets.

use incular_config::{
    Axis, Locale, LocaleResolver, LocalizationCatalog, LocalizedMessage, RuntimeEnvironment,
    TargetPlatform, TextDirection,
};
use incular_core::{Color, FlutterError, InheritedOwner};
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_text::{
    TextAlign, TextHeightBehavior, TextOverflow, TextScaler, TextStyle, TextWidthBasis,
};
use std::{
    any::{Any, TypeId},
    cell::{Cell, OnceCell},
    rc::Rc,
};
use typed_builder::TypedBuilder;

use crate::inherited_data::ThemeCapture;
use crate::tree::InheritedScopeValue;
use crate::{BuildContext, Builder, LayoutBuilder, Widget};

pub use incular_config::{ContentSensitivity, DisplayCornerRadii, MediaQueryEdges};

/// A typed, window-local environment snapshot for descendants that need
/// viewport, scale, safe-area, brightness, or accessibility information.
/// The runtime installs its authoritative snapshot on each `WidgetTree`; this
/// descriptor is useful for isolated subtrees and deterministic tests.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct MediaQuery {
    #[builder(setter(transform = |data: RuntimeEnvironment| normalize_media_query(data)))]
    data: RuntimeEnvironment,
    #[builder(setter(into))]
    child: Widget,
}

/// The renderer-neutral data carried by [`MediaQuery`]. Incular's runtime
/// environment already owns viewport, scale, safe-area, brightness, and
/// accessibility values, so this is an alias rather than a second snapshot
/// type to keep synchronized.
pub type MediaQueryData = RuntimeEnvironment;

#[track_caller]
fn required_media_query<T>(context: &BuildContext<'_>, value: Option<T>) -> T {
    match value {
        Some(value) => value,
        None => missing_media_query_panic(context),
    }
}

#[cold]
#[track_caller]
fn missing_media_query_panic(context: &BuildContext<'_>) -> ! {
    let error = crate::tree::missing_media_query(context);
    if cfg!(debug_assertions) {
        panic!("{}", error.to_string_deep());
    }
    panic!("{error}");
}

macro_rules! media_field {
    ($read:ident, $maybe:ident, $ty:ty, $context_read:ident, $fallback:expr) => {
        #[doc = concat!("Reads only the nearest MediaQuery's `", stringify!($context_read), "` aspect, or its default.")]
        #[must_use]
        pub fn $read(context: &BuildContext<'_>) -> $ty {
            Self::$maybe(context).unwrap_or_else(|| $fallback)
        }

        #[doc = concat!("Subscribes to `", stringify!($context_read), "` in the nearest MediaQuery, if one exists.")]
        #[must_use]
        pub fn $maybe(context: &BuildContext<'_>) -> Option<$ty> {
            context.has_media_query_scope().then(|| context.$context_read())
        }
    };
    ($read:ident, $maybe:ident, $ty:ty, $context_read:ident) => {
        #[doc = concat!("Reads only the nearest MediaQuery's `", stringify!($context_read), "` aspect. Panics without a MediaQuery.")]
        #[must_use]
        #[track_caller]
        pub fn $read(context: &BuildContext<'_>) -> $ty {
            required_media_query(context, Self::$maybe(context))
        }

        #[doc = concat!("Subscribes to `", stringify!($context_read), "` in the nearest MediaQuery, if one exists.")]
        #[must_use]
        pub fn $maybe(context: &BuildContext<'_>) -> Option<$ty> {
            context.has_media_query_scope().then(|| context.$context_read())
        }
    };
}

impl MediaQuery {
    #[must_use]
    pub fn new(data: RuntimeEnvironment, child: impl Into<Widget>) -> Self {
        Self {
            data: normalize_media_query(data),
            child: child.into(),
        }
    }

    /// Projects the selected view's metrics and installs a live MediaQuery.
    /// A surrounding MediaQuery supplies platform preferences, but never
    /// the selected view's dimensions, insets or gesture geometry.
    #[must_use]
    pub fn from_view(view: crate::ViewController, child: impl Into<Widget>) -> Widget {
        Self::from_view_source(view, child.into(), true)
    }

    /// Legacy window projection: use the chosen window's own platform
    /// values instead of inheriting an enclosing MediaQuery's overrides.
    /// The caller supplies the window's view explicitly so other mounted
    /// windows cannot accidentally become the source.
    #[must_use]
    pub fn from_window(view: crate::ViewController, child: impl Into<Widget>) -> Widget {
        Self::from_view_source(view, child.into(), false)
    }

    /// Takes the matching direct snapshot for [Self::from_window].
    #[must_use]
    pub fn data_from_window(view: &crate::ViewController) -> MediaQueryData {
        Self::data_from_view(view, None)
    }

    fn from_view_source(
        view: crate::ViewController,
        child: Widget,
        inherit_platform_data: bool,
    ) -> Widget {
        Widget::stateful_builder(view.revision_cell(), move |context| {
            // Absent parent data differs from the root runtime snapshot.
            // Legacy window scopes deliberately never subscribe to it.
            let parent = inherit_platform_data
                .then(|| context.depend_on_shared::<RuntimeEnvironment>())
                .flatten();
            let data = Self::data_from_view(&view, parent.as_deref());
            let scaler = if parent.is_some() {
                Self::text_scaler_of(context)
            } else {
                TextScaler::system(data.text_scale)
            };
            Self::with_text_scaler(data, scaler, child.clone())
        })
    }

    /// Installs the media scope for an application hosted by the retained
    /// runtime's current view. A native View scope can already supply it.
    pub(crate) fn from_runtime_view(child: Widget) -> Widget {
        Builder::new(move |context| {
            Self::with_text_scaler(
                context.effective_media_query(),
                Self::text_scaler_of(context),
                child.clone(),
            )
        })
        .into()
    }

    /// Subscribes only to the nearest MediaQuery's hardware corner radii.
    /// Panics if no MediaQuery is present; an unreported value returns None.
    #[must_use]
    pub fn display_corner_radii_of(context: &BuildContext<'_>) -> Option<DisplayCornerRadii> {
        required_media_query(context, context.media_query_display_corner_radii())
    }

    /// The nearest MediaQuery's corner radii, or None without a value or scope.
    #[must_use]
    pub fn maybe_display_corner_radii_of(context: &BuildContext<'_>) -> Option<DisplayCornerRadii> {
        context.media_query_display_corner_radii().flatten()
    }

    /// Reads the nearest scoped text scaler, or the host view's system scaler.
    /// This subscribes only to text scaling, not unrelated view metrics.
    #[must_use]
    pub fn text_scaler_of(context: &BuildContext<'_>) -> TextScaler {
        context.effective_text_scaler()
    }

    /// Restricts the inherited text scaler to a range without changing other
    /// media preferences. Equal bounds produce an explicit linear scaler.
    #[must_use]
    #[track_caller]
    pub fn with_clamped_text_scaling(min: f32, max: f32, child: impl Into<Widget>) -> Widget {
        TextScaler::NO_SCALING
            .try_clamp(min, max)
            .expect("invalid MediaQuery text scale bounds");
        let child = child.into();
        Builder::new(move |context| {
            let scaler = Self::text_scaler_of(context)
                .try_clamp(min, max)
                .expect("validated text scale bounds");
            Self::with_text_scaler(context.effective_media_query(), scaler, child.clone())
        })
        .into()
    }

    /// Installs an explicit text scaling policy without changing the other
    /// inherited media settings. Legacy readers see its compatibility factor.
    #[must_use]
    pub fn with_text_scaler(
        mut data: MediaQueryData,
        scaler: TextScaler,
        child: impl Into<Widget>,
    ) -> Widget {
        data.text_scale = scaler.factor();
        Self::new(
            data,
            Widget::compared_environment_scope(
                Rc::new(crate::tree::MediaQueryTextScale(scaler)),
                child.into(),
            ),
        )
        .into()
    }

    /// Snapshots the metrics of one view using an optional explicit source
    /// for platform preferences (Flutter's `MediaQueryData.fromView`).
    #[must_use]
    pub fn data_from_view(
        view: &crate::ViewController,
        platform: Option<&MediaQueryData>,
    ) -> MediaQueryData {
        let mut data = view.data().environment;
        data.navigation_mode = incular_config::NavigationMode::Traditional;
        if let Some(platform) = platform {
            data.text_scale = platform.text_scale;
            data.brightness = platform.brightness;
            data.accessible_navigation = platform.accessible_navigation;
            data.invert_colors = platform.invert_colors;
            data.reduced_motion = platform.reduced_motion;
            data.disable_animations = platform.disable_animations;
            data.bold_text = platform.bold_text;
            data.high_contrast = platform.high_contrast;
            data.on_off_switch_labels = platform.on_off_switch_labels;
            data.supports_announce = platform.supports_announce;
            data.always_use_24_hour_format = platform.always_use_24_hour_format;
            data.navigation_mode = platform.navigation_mode;
            data.supports_showing_system_context_menu =
                platform.supports_showing_system_context_menu;
            data.line_height_scale_factor_override = platform
                .line_height_scale_factor_override
                .or(data.line_height_scale_factor_override);
            data.letter_spacing_override = platform
                .letter_spacing_override
                .or(data.letter_spacing_override);
            data.word_spacing_override = platform
                .word_spacing_override
                .or(data.word_spacing_override);
            data.paragraph_spacing_override = platform
                .paragraph_spacing_override
                .or(data.paragraph_spacing_override);
        }
        data
    }

    /// Returns the platform text scaling policy captured from this view.
    /// A previously captured policy is unaffected by later view updates.
    #[must_use]
    pub fn system_text_scaler_from_view(view: &crate::ViewController) -> TextScaler {
        TextScaler::system(Self::data_from_view(view, None).text_scale)
    }

    /// Subscribes to all data in the nearest MediaQuery, if present.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<MediaQueryData> {
        context.depend_on()
    }

    /// Subscribes to the nearest MediaQuery or returns its missing-ancestor
    /// diagnostic. This never substitutes the unscoped host environment.
    ///
    /// # Errors
    /// Returns the requesting widget and its ownership chain when there is
    /// no inherited MediaQuery.
    pub fn try_of(context: &BuildContext<'_>) -> Result<MediaQueryData, FlutterError> {
        Self::maybe_of(context).ok_or_else(|| crate::tree::missing_media_query(context))
    }

    /// Subscribes to all data in the nearest MediaQuery.
    ///
    /// Panics with the mounted ownership chain if the context has no MediaQuery ancestor.
    #[must_use]
    #[track_caller]
    pub fn of(context: &BuildContext<'_>) -> MediaQueryData {
        required_media_query(context, Self::maybe_of(context))
    }

    /// Reads and subscribes to the nearest media size only.
    #[must_use]
    pub fn maybe_size_of(context: &BuildContext<'_>) -> Option<incular_core::Size> {
        context.media_query_size()
    }

    #[must_use]
    #[track_caller]
    pub fn size_of(context: &BuildContext<'_>) -> incular_core::Size {
        required_media_query(context, Self::maybe_size_of(context))
    }

    /// Reads and subscribes to the nearest media device-pixel ratio only.
    #[must_use]
    pub fn maybe_device_pixel_ratio_of(context: &BuildContext<'_>) -> Option<f64> {
        context.media_query_device_pixel_ratio()
    }

    #[must_use]
    #[track_caller]
    pub fn device_pixel_ratio_of(context: &BuildContext<'_>) -> f64 {
        required_media_query(context, Self::maybe_device_pixel_ratio_of(context))
    }

    /// Reads and subscribes to the nearest media width only.
    #[must_use]
    pub fn maybe_width_of(context: &BuildContext<'_>) -> Option<f32> {
        context.media_query_width()
    }

    #[must_use]
    #[track_caller]
    pub fn width_of(context: &BuildContext<'_>) -> f32 {
        required_media_query(context, Self::maybe_width_of(context))
    }

    /// Reads and subscribes to the nearest media height only.
    #[must_use]
    pub fn maybe_height_of(context: &BuildContext<'_>) -> Option<f32> {
        context.media_query_height()
    }

    #[must_use]
    #[track_caller]
    pub fn height_of(context: &BuildContext<'_>) -> f32 {
        required_media_query(context, Self::maybe_height_of(context))
    }

    /// Reads the nearest media orientation, only subscribing when it changes.
    #[must_use]
    pub fn maybe_orientation_of(context: &BuildContext<'_>) -> Option<Orientation> {
        context.media_query_orientation()
    }

    #[must_use]
    #[track_caller]
    pub fn orientation_of(context: &BuildContext<'_>) -> Orientation {
        required_media_query(context, Self::maybe_orientation_of(context))
    }

    /// Reads only the closest MediaQuery's animation preference.
    #[must_use]
    pub fn maybe_disable_animations_of(context: &BuildContext<'_>) -> Option<bool> {
        context.media_query_disable_animations()
    }

    #[must_use]
    #[track_caller]
    pub fn disable_animations_of(context: &BuildContext<'_>) -> bool {
        required_media_query(context, Self::maybe_disable_animations_of(context))
    }

    /// Reads only the nearest scope's separate reduced-motion preference.
    #[must_use]
    pub fn maybe_reduce_motion_of(context: &BuildContext<'_>) -> Option<bool> {
        context.media_query_reduce_motion()
    }

    #[must_use]
    #[track_caller]
    pub fn reduce_motion_of(context: &BuildContext<'_>) -> bool {
        required_media_query(context, Self::maybe_reduce_motion_of(context))
    }

    media_field!(
        padding_of,
        maybe_padding_of,
        incular_config::EdgeInsets,
        safe_insets
    );
    media_field!(
        view_padding_of,
        maybe_view_padding_of,
        incular_config::EdgeInsets,
        view_padding
    );
    media_field!(
        view_insets_of,
        maybe_view_insets_of,
        incular_config::EdgeInsets,
        view_insets
    );
    media_field!(
        system_gesture_insets_of,
        maybe_system_gesture_insets_of,
        incular_config::EdgeInsets,
        system_gesture_insets
    );
    media_field!(
        always_use_24_hour_format_of,
        maybe_always_use_24_hour_format_of,
        bool,
        always_use_24_hour_format
    );
    media_field!(
        accessible_navigation_of,
        maybe_accessible_navigation_of,
        bool,
        accessible_navigation
    );
    media_field!(
        invert_colors_of,
        maybe_invert_colors_of,
        bool,
        invert_colors
    );
    media_field!(
        high_contrast_of,
        maybe_high_contrast_of,
        bool,
        high_contrast,
        false
    );
    media_field!(
        on_off_switch_labels_of,
        maybe_on_off_switch_labels_of,
        bool,
        on_off_switch_labels,
        false
    );
    media_field!(
        supports_announce_of,
        maybe_supports_announce_of,
        bool,
        supports_announce,
        false
    );
    media_field!(bold_text_of, maybe_bold_text_of, bool, bold_text, false);
    media_field!(
        navigation_mode_of,
        maybe_navigation_mode_of,
        incular_config::NavigationMode,
        navigation_mode
    );
    media_field!(
        display_features_of,
        maybe_display_features_of,
        Vec<incular_config::DisplayFeature>,
        display_features
    );

    /// Nearest MediaQuery's device gesture configuration. Panics without a scope.
    #[must_use]
    #[track_caller]
    pub fn gesture_settings_of(
        context: &BuildContext<'_>,
    ) -> incular_config::DeviceGestureSettings {
        required_media_query(context, Self::maybe_gesture_settings_of(context))
    }

    /// Subscribes only to the nearest MediaQuery's gesture configuration.
    #[must_use]
    pub fn maybe_gesture_settings_of(
        context: &BuildContext<'_>,
    ) -> Option<incular_config::DeviceGestureSettings> {
        context.media_query_gesture_settings()
    }

    /// Reads the nearest scoped brightness, defaulting to light.
    #[must_use]
    pub fn platform_brightness_of(context: &BuildContext<'_>) -> incular_config::Brightness {
        Self::maybe_platform_brightness_of(context).unwrap_or(incular_config::Brightness::Light)
    }

    /// Subscribes only to the nearest MediaQuery's brightness, if present.
    #[must_use]
    pub fn maybe_platform_brightness_of(
        context: &BuildContext<'_>,
    ) -> Option<incular_config::Brightness> {
        context.media_query_platform_brightness()
    }

    /// The text scaler of the nearest MediaQuery, without host fallback.
    #[must_use]
    pub fn maybe_text_scaler_of(context: &BuildContext<'_>) -> Option<TextScaler> {
        context.media_query_text_scaler()
    }

    /// The compatibility scale factor of the nearest MediaQuery, or 1.
    #[must_use]
    pub fn text_scale_factor_of(context: &BuildContext<'_>) -> f32 {
        Self::maybe_text_scale_factor_of(context).unwrap_or(1.)
    }

    /// Subscribes to the nearest MediaQuery's compatibility scale factor.
    #[must_use]
    pub fn maybe_text_scale_factor_of(context: &BuildContext<'_>) -> Option<f32> {
        context.media_query_text_scale()
    }

    /// Removes selected safe padding from the nearest media scope.
    #[must_use]
    pub fn remove_padding(child: impl Into<Widget>, edges: MediaQueryEdges) -> Widget {
        Self::map_query(child, move |data| data.remove_padding(edges))
    }

    /// Removes only current layout padding, without modifying persistent
    /// view padding. Animated scroll views split MediaQuery padding this way.
    pub(crate) fn remove_only_padding(child: impl Into<Widget>, edges: MediaQueryEdges) -> Widget {
        Self::map_query(child, move |mut data| {
            let padding = data.safe_insets;
            data.safe_insets = incular_config::EdgeInsets::only(
                if edges.left { 0. } else { padding.left },
                if edges.top { 0. } else { padding.top },
                if edges.right { 0. } else { padding.right },
                if edges.bottom { 0. } else { padding.bottom },
            );
            data
        })
    }

    /// Removes selected transient insets from the nearest media scope.
    #[must_use]
    pub fn remove_view_insets(child: impl Into<Widget>, edges: MediaQueryEdges) -> Widget {
        Self::map_query(child, move |data| data.remove_view_insets(edges))
    }

    /// Removes selected persistent view padding from the nearest media scope.
    #[must_use]
    pub fn remove_view_padding(child: impl Into<Widget>, edges: MediaQueryEdges) -> Widget {
        Self::map_query(child, move |data| data.remove_view_padding(edges))
    }

    fn map_query(
        child: impl Into<Widget>,
        map: impl Fn(RuntimeEnvironment) -> RuntimeEnvironment + 'static,
    ) -> Widget {
        let child = child.into();
        Builder::new(move |context| {
            Self::new(map(context.effective_media_query()), child.clone()).into()
        })
        .into()
    }

    /// Creates a local copy of the nearest media data with all four text
    /// style overrides replaced. Passing None clears that inherited override.
    #[must_use]
    pub fn apply_text_style_overrides(
        child: impl Into<Widget>,
        line_height_scale_factor: Option<f32>,
        letter_spacing: Option<f32>,
        word_spacing: Option<f32>,
        paragraph_spacing: Option<f32>,
    ) -> Widget {
        Self::map_query(child, move |mut data| {
            data.line_height_scale_factor_override = line_height_scale_factor;
            data.letter_spacing_override = letter_spacing;
            data.word_spacing_override = word_spacing;
            data.paragraph_spacing_override = paragraph_spacing;
            data
        })
    }

    #[must_use]
    pub fn data(&self) -> &RuntimeEnvironment {
        &self.data
    }

    #[must_use]
    pub fn into_data(self) -> RuntimeEnvironment {
        self.data
    }
}

fn normalize_media_query(data: RuntimeEnvironment) -> RuntimeEnvironment {
    let explicitly_zero = data.text_scale == 0.;
    let mut data = data.normalized();
    if explicitly_zero {
        // Unlike a native configuration, a scoped linear scaler may
        // intentionally make text invisible with a factor of zero.
        data.text_scale = 0.;
    }
    data
}

impl From<MediaQuery> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: MediaQuery) -> Self {
        Widget::compared_environment_scope(Rc::new(value.data), value.child)
    }
}

/// Typed localization scope for a retained subtree.
///
/// Catalog storage remains application-owned through [`LocalizationCatalog`]
/// and is exposed to deferred builders as `(Locale, Rc<dyn
/// LocalizationCatalog>)`. This keeps locale selection in `incular-config`
/// without recreating Flutter's delegate/inherited-widget hierarchy.
#[derive(Clone, TypedBuilder)]
pub struct Localizations {
    #[builder(setter(into))]
    locale: Locale,
    #[builder(setter(
        fn transform<C>(catalog: C) -> Rc<dyn LocalizationCatalog>
        where
            C: LocalizationCatalog + 'static,
        {
            Rc::new(catalog)
        }
    ))]
    catalog: Rc<dyn LocalizationCatalog>,
    #[builder(default)]
    application_level: bool,
    #[builder(setter(into))]
    child: Widget,
}

impl Localizations {
    #[must_use]
    pub fn new(
        locale: Locale,
        catalog: impl LocalizationCatalog + 'static,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            locale,
            catalog: Rc::new(catalog),
            application_level: false,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn locale(&self) -> &Locale {
        &self.locale
    }

    /// Resolves a message from the nearest catalog and subscribes to that
    /// scope, so a locale or catalog change rebuilds the reader.
    #[must_use]
    pub fn maybe_text_of(context: &BuildContext<'_>, key: &str) -> Option<String> {
        let scope = context.depend_on_shared::<(Locale, Rc<dyn LocalizationCatalog>)>()?;
        LocaleResolver::resolve_message(std::slice::from_ref(&scope.0), scope.1.as_ref(), key)
            .map(|message| message.value.to_owned())
    }

    /// Reads and subscribes to the nearest localization scope.
    #[must_use]
    pub fn maybe_locale_of(context: &BuildContext<'_>) -> Option<Locale> {
        context
            .depend_on::<(Locale, Rc<dyn LocalizationCatalog>)>()
            .map(|(locale, _)| locale)
    }

    /// Reads and subscribes to the nearest localization scope.
    ///
    /// Panics when the context has no Localizations ancestor.
    #[must_use]
    #[track_caller]
    pub fn locale_of(context: &BuildContext<'_>) -> Locale {
        Self::maybe_locale_of(context)
            .expect("Localizations::locale_of requires a Localizations ancestor")
    }

    #[doc(hidden)]
    pub fn with_shared_catalog(
        locale: Locale,
        catalog: Rc<dyn LocalizationCatalog>,
        child: Widget,
    ) -> Self {
        Self {
            locale,
            catalog,
            application_level: false,
            child,
        }
    }

    /// Leaves semantic pronunciation to the application instead of marking
    /// this locale as an override on every descendant accessibility node.
    #[must_use]
    pub fn application_level(mut self, value: bool) -> Self {
        self.application_level = value;
        self
    }

    #[must_use]
    pub fn catalog(&self) -> &Rc<dyn LocalizationCatalog> {
        &self.catalog
    }

    /// Replaces the preferred locale while retaining the same catalog and
    /// child subtree. Rebuilding a scope with this value invalidates only
    /// descendants that read the localization environment.
    #[must_use]
    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self
    }

    /// Resolves a message key through ICU4X locale fallback and this scope's
    /// application-owned catalog.
    #[must_use]
    pub fn resolve(&self, key: &str) -> Option<LocalizedMessage<'_>> {
        LocaleResolver::resolve_message(
            std::slice::from_ref(&self.locale),
            self.catalog.as_ref(),
            key,
        )
    }

    #[must_use]
    pub fn text(&self, key: &str) -> Option<String> {
        self.resolve(key).map(|message| message.value.to_owned())
    }

    #[must_use]
    pub fn text_direction(&self) -> TextDirection {
        LocaleResolver::text_direction(&self.locale)
    }
}

impl From<Localizations> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Localizations) -> Self {
        let direction = value.text_direction();
        let locale = value.locale.clone();
        let application_level = value.application_level;
        let child = Directionality::new(direction, value.child).into();
        // Whoever follows only the language finds it as below an application
        // shell without a catalog.
        let child = Widget::compared_environment_scope(Rc::new(value.locale.clone()), child);
        let scope = Widget::environment_scope_with_notification(
            (value.locale, value.catalog),
            child,
            |(locale, catalog), (old_locale, old_catalog)| {
                locale != old_locale || !Rc::ptr_eq(catalog, old_catalog)
            },
        );
        if application_level {
            Builder::new(move |context| {
                if let Some(host) = context.find::<incular_platform::ApplicationLocale>() {
                    host.publish(locale.clone());
                }
                scope.clone()
            })
            .into()
        } else {
            crate::Semantics::new(scope)
                .container(true)
                .locale_for_subtree(locale)
                .into()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DefaultSelectionData {
    pub(crate) cursor_color: Option<Color>,
    pub(crate) selection_color: Option<Color>,
    pub(crate) handle_color: Option<Color>,
    pub(crate) mouse_cursor: Option<crate::MouseCursor>,
}

/// Ambient selection colors and selectable-text pointer cursor.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct DefaultSelectionStyle {
    #[builder(default, setter(strip_option))]
    cursor_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    selection_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    handle_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    mouse_cursor: Option<crate::MouseCursor>,
    #[builder(setter(into))]
    child: Widget,
}

impl DefaultSelectionStyle {
    /// The neutral default used by Text if no inherited color was supplied.
    pub const DEFAULT_COLOR: Color = Color::from_argb32(0x8080_8080);

    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            cursor_color: None,
            selection_color: None,
            handle_color: None,
            mouse_cursor: None,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn cursor_color(mut self, color: Color) -> Self {
        self.cursor_color = Some(color);
        self
    }

    #[must_use]
    pub fn selection_color(mut self, color: Color) -> Self {
        self.selection_color = Some(color);
        self
    }

    #[must_use]
    pub fn handle_color(mut self, color: Color) -> Self {
        self.handle_color = Some(color);
        self
    }

    /// Sets the pointer cursor of selectable Text, not the insertion caret.
    #[must_use]
    pub fn mouse_cursor(mut self, cursor: crate::MouseCursor) -> Self {
        self.mouse_cursor = Some(cursor);
        self
    }

    /// Applies these values over the nearest inherited selection style.
    /// Omitted fields retain the parent's values rather than resetting them.
    #[must_use]
    pub fn merge(self) -> Widget {
        Builder::new(move |context| {
            let mut style = self.clone();
            let parent = context
                .depend_on::<DefaultSelectionData>()
                .unwrap_or_default();
            style.cursor_color = style.cursor_color.or(parent.cursor_color);
            style.selection_color = style.selection_color.or(parent.selection_color);
            style.handle_color = style.handle_color.or(parent.handle_color);
            style.mouse_cursor = style.mouse_cursor.or(parent.mouse_cursor);
            style.into()
        })
        .into()
    }
}

impl From<DefaultSelectionStyle> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DefaultSelectionStyle) -> Self {
        let style = DefaultSelectionData {
            cursor_color: value.cursor_color,
            selection_color: value.selection_color,
            handle_color: value.handle_color,
            mouse_cursor: value.mouse_cursor,
        };
        crate::InheritedTheme::scope(style, value.child)
    }
}

/// Directionality provides ambient text direction (`Ltr` or `Rtl`) to its subtree.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Directionality {
    text_direction: TextDirection,
    #[builder(setter(into))]
    child: Widget,
}

impl Directionality {
    /// Tracks the nearest inherited direction, or returns none when the
    /// context is outside any Directionality.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<TextDirection> {
        context.text_direction()
    }

    /// Tracks the nearest inherited direction.
    ///
    /// # Panics
    ///
    /// Panics when the context is outside any Directionality. Use
    /// [`Self::maybe_of`] to check for an optional provider.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> TextDirection {
        Self::maybe_of(context).expect("No Directionality widget found.")
    }

    #[must_use]
    pub fn new(text_direction: TextDirection, child: impl Into<Widget>) -> Self {
        Self {
            text_direction,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn text_direction(&self) -> TextDirection {
        self.text_direction
    }
}

impl From<Directionality> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Directionality) -> Self {
        Widget::compared_environment_scope(Rc::new(value.text_direction), value.child)
    }
}

/// Sets the default [`TextStyle`] and paragraph policy for descendant
/// [`Text`](crate::Text) widgets (Flutter `DefaultTextStyle`). A `Text` that
/// states its own alignment, wrapping, overflow or line cap keeps it; the rest
/// inherit from the nearest ancestor. The paragraph options are not merged
/// across nested `DefaultTextStyle` widgets; the nearest one applies.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct DefaultTextStyle {
    pub(crate) style: TextStyle,
    #[builder(default, setter(into))]
    pub(crate) paragraph: DefaultTextParagraph,
    #[builder(setter(into))]
    pub(crate) child: Widget,
}

/// The paragraph options an ancestor [`DefaultTextStyle`] supplies to `Text`.
/// Environment value of the paragraph options; `None` leaves the built-in default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DefaultTextParagraph {
    pub(crate) align: Option<TextAlign>,
    pub(crate) soft_wrap: Option<bool>,
    pub(crate) max_lines: Option<usize>,
    pub(crate) overflow: Option<TextOverflow>,
    pub(crate) height_behavior: Option<TextHeightBehavior>,
    pub(crate) width_basis: Option<TextWidthBasis>,
}

impl DefaultTextParagraph {
    /// The configured maximum number of lines, if one was supplied.
    #[must_use]
    pub const fn max_lines(self) -> Option<usize> {
        self.max_lines
    }
}

impl DefaultTextStyle {
    #[must_use]
    pub fn new(style: TextStyle, child: impl Into<Widget>) -> Self {
        Self {
            style,
            paragraph: DefaultTextParagraph::default(),
            child: child.into(),
        }
    }

    /// Flutter `DefaultTextStyle.textAlign`.
    #[must_use]
    pub fn text_align(mut self, align: TextAlign) -> Self {
        self.paragraph.align = Some(align);
        self
    }

    /// Flutter `DefaultTextStyle.softWrap`.
    #[must_use]
    pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.paragraph.soft_wrap = Some(soft_wrap);
        self
    }

    /// Flutter `DefaultTextStyle.overflow`.
    #[must_use]
    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.paragraph.overflow = Some(overflow);
        self
    }

    /// Flutter `DefaultTextStyle.maxLines`: a line cap for descendant `Text`
    /// that does not state its own.
    #[must_use]
    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.paragraph.max_lines = Some(max_lines);
        self
    }

    /// Selects the width measurement for descendant paragraphs.
    #[must_use]
    pub fn text_width_basis(mut self, basis: TextWidthBasis) -> Self {
        self.paragraph.width_basis = Some(basis);
        self
    }

    /// Applies paragraph height behavior before considering any surrounding
    /// `DefaultTextHeightBehavior`. An explicit value on `Text` still wins.
    #[must_use]
    pub fn text_height_behavior(mut self, behavior: TextHeightBehavior) -> Self {
        self.paragraph.height_behavior = Some(behavior);
        self
    }

    #[must_use]
    pub fn style(&self) -> &TextStyle {
        &self.style
    }

    /// Merges the supplied style and paragraph preferences into the ambient
    /// defaults. Ordinary DefaultTextStyle replaces them instead.
    #[must_use]
    pub fn merge(self) -> Widget {
        Builder::new(move |context| self.merged_at(context).into()).into()
    }

    /// What [`Self::merge`] publishes for `context`, for a caller that
    /// already is in a builder.
    #[doc(hidden)]
    #[must_use]
    pub fn merged_at(&self, context: &BuildContext<'_>) -> Self {
        let parent = context
            .depend_on::<DefaultTextParagraph>()
            .unwrap_or_default();
        let style = context.depend_on_shared::<TextStyle>().map_or_else(
            || TextStyle::default().merge(&self.style),
            |base| base.merge(&self.style),
        );
        let overrides = self.paragraph;
        Self::new(style, self.child.clone()).with_paragraph(DefaultTextParagraph {
            align: overrides.align.or(parent.align),
            soft_wrap: overrides.soft_wrap.or(parent.soft_wrap),
            max_lines: overrides.max_lines.or(parent.max_lines),
            overflow: overrides.overflow.or(parent.overflow),
            height_behavior: overrides.height_behavior.or(parent.height_behavior),
            width_basis: overrides.width_basis.or(parent.width_basis),
        })
    }

    /// Sets every paragraph option at once; used by the animated variant.
    #[must_use]
    pub(crate) fn with_paragraph(mut self, paragraph: DefaultTextParagraph) -> Self {
        self.paragraph = paragraph;
        self
    }
}

impl DefaultTextStyle {
    /// Splits the widget into what it publishes and its child. One element
    /// publishes the style, the paragraph options and `also`.
    pub(crate) fn into_scope(
        self,
        also: Option<InheritedScopeValue>,
    ) -> (InheritedScopeValue, Widget) {
        static CAPTURE: ThemeCapture = ThemeCapture {
            theme_type: TypeId::of::<DefaultTextStyle>(),
            snapshot: |scope| {
                let style = scope.shared_value::<TextStyle>().expect("the text style");
                let paragraph = *scope
                    .shared_value::<DefaultTextParagraph>()
                    .expect("the paragraph options");
                Rc::new(move |child| {
                    DefaultTextStyle::new((*style).clone(), child)
                        .with_paragraph(paragraph)
                        .into()
                })
            },
        };
        thread_local! {
            /// Most styles come without paragraph options and share these.
            static NO_OPTIONS: Rc<DefaultTextParagraph> = Rc::default();
        }
        let paragraph = if self.paragraph == DefaultTextParagraph::default() {
            NO_OPTIONS.with(Rc::clone)
        } else {
            Rc::new(self.paragraph)
        };
        let mut options = InheritedScopeValue::from_comparable(paragraph);
        if let Some(also) = also {
            options = options.also(also);
        }
        let scope = InheritedScopeValue::from_comparable(Rc::new(self.style))
            .also(options)
            .captured_by(&CAPTURE);
        (scope, self.child)
    }
}

impl From<DefaultTextStyle> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DefaultTextStyle) -> Self {
        let (scope, child) = value.into_scope(None);
        Widget::scope_value(scope, child)
    }
}

/// Flutter's `DefaultTextHeightBehavior`: the [`TextHeightBehavior`] of
/// descendant [`Text`](crate::Text) and [`EditableText`](crate::EditableText)
/// widgets that set none.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultTextHeightBehavior {
    behavior: TextHeightBehavior,
    child: Widget,
}

impl DefaultTextHeightBehavior {
    #[must_use]
    pub fn new(behavior: TextHeightBehavior, child: impl Into<Widget>) -> Self {
        Self {
            behavior,
            child: child.into(),
        }
    }

    /// `DefaultTextHeightBehavior.maybeOf`.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<TextHeightBehavior> {
        context.depend_on::<TextHeightBehavior>()
    }
}

impl From<DefaultTextHeightBehavior> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DefaultTextHeightBehavior) -> Self {
        crate::InheritedTheme::scope(value.behavior, value.child)
    }
}

/// Device / viewport orientation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

/// Builds a widget subtree depending on the parent's orientation.
type OrientationCallback = Rc<dyn for<'a> Fn(&BuildContext<'a>, Orientation) -> Widget>;

/// Builds from local layout constraints rather than the device dimensions.
/// Equal widths and heights, including two unbounded axes, prefer portrait.
#[derive(Clone)]
pub struct OrientationBuilder {
    builder: OrientationCallback,
}

impl OrientationBuilder {
    #[must_use]
    pub fn new<W>(builder: impl for<'a> Fn(&BuildContext<'a>, Orientation) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            builder: Rc::new(move |ctx, orient| builder(ctx, orient).into()),
        }
    }
}

impl From<OrientationBuilder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: OrientationBuilder) -> Self {
        let builder = value.builder;
        LayoutBuilder::new(move |context, constraints| {
            let orientation = if constraints.max_width() > constraints.max_height() {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            };
            builder(context, orientation)
        })
        .into()
    }
}

/// Builds from the nearest [`MediaQuery`]'s orientation rather than the
/// parent's layout constraints. Only changes to that inherited aspect
/// trigger a media-driven rebuild.
///
/// Like [`MediaQuery::orientation_of`], this requires a MediaQuery ancestor.
#[derive(Clone)]
pub struct DeviceOrientationBuilder {
    builder: OrientationCallback,
}

impl DeviceOrientationBuilder {
    #[must_use]
    pub fn new<W>(builder: impl for<'a> Fn(&BuildContext<'a>, Orientation) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            builder: Rc::new(move |context, orientation| builder(context, orientation).into()),
        }
    }
}

impl From<DeviceOrientationBuilder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DeviceOrientationBuilder) -> Self {
        let builder = value.builder;
        Builder::new(move |context| builder(context, MediaQuery::orientation_of(context))).into()
    }
}

/// Flutter's `ScrollConfiguration`: the [`ScrollBehavior`] descendant scroll
/// views follow for physics they do not set, drag devices, scrollbars and
/// velocity tracking.
///
/// [`ScrollBehavior`]: crate::ScrollBehavior
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ScrollConfiguration {
    #[builder(default)]
    behavior: crate::ScrollBehavior,
    #[builder(setter(into))]
    child: Widget,
}

impl ScrollConfiguration {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            behavior: crate::ScrollBehavior::new(),
            child: child.into(),
        }
    }

    #[must_use]
    pub fn behavior(mut self, behavior: crate::ScrollBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    /// The nearest inherited scroll behavior, or the platform defaults if
    /// no ancestor supplied one. A build that reads this value tracks it.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> crate::ScrollBehavior {
        context
            .depend_on::<crate::ScrollBehavior>()
            .unwrap_or_default()
    }

    /// Shorthand for a behavior whose physics override the platform's.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.behavior = self.behavior.physics(physics);
        self
    }

    #[must_use]
    pub fn get_behavior(&self) -> &crate::ScrollBehavior {
        &self.behavior
    }
}

impl From<ScrollConfiguration> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ScrollConfiguration) -> Self {
        Widget::compared_environment_scope(Rc::new(value.behavior), value.child)
    }
}

/// Associates a [`ScrollController`] with the subtree as the default primary scroll controller.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct PrimaryScrollController {
    controller: ScrollController,
    #[builder(default = default_primary_scroll_platforms(), setter(skip))]
    automatically_inherit_for_platforms: Rc<[TargetPlatform]>,
    #[builder(default = Some(Axis::Vertical))]
    scroll_direction: Option<Axis>,
    #[builder(setter(into))]
    child: Widget,
}

impl PrimaryScrollController {
    #[must_use]
    pub fn new(controller: ScrollController, child: impl Into<Widget>) -> Self {
        Self {
            controller,
            automatically_inherit_for_platforms: default_primary_scroll_platforms(),
            scroll_direction: Some(Axis::Vertical),
            child: child.into(),
        }
    }

    #[must_use]
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// The platforms on which eligible scroll views inherit automatically.
    #[must_use]
    pub fn inheriting_platforms(&self) -> &[TargetPlatform] {
        &self.automatically_inherit_for_platforms
    }

    #[must_use]
    pub fn automatically_inherit_for_platforms(
        mut self,
        platforms: impl IntoIterator<Item = TargetPlatform>,
    ) -> Self {
        self.automatically_inherit_for_platforms = platforms.into_iter().collect();
        self
    }

    /// Configures the automatically inherited axis; None requires explicit primary.
    #[must_use]
    pub fn scroll_direction(mut self, axis: Option<Axis>) -> Self {
        self.scroll_direction = axis;
        self
    }

    /// Masks the nearest controller without masking unrelated inherited values.
    #[must_use]
    pub fn none(child: impl Into<Widget>) -> Widget {
        Widget::environment_scope(PrimaryScrollScope::default(), child.into())
    }

    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<ScrollController> {
        context.depend_on::<PrimaryScrollScope>()?.controller
    }

    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> ScrollController {
        Self::maybe_of(context)
            .expect("PrimaryScrollController::of requires an enclosing controller")
    }

    /// Whether a view with no explicit controller or primary flag inherits.
    #[must_use]
    pub fn should_inherit(context: &BuildContext<'_>, axis: Axis) -> bool {
        let platform = ScrollConfiguration::of(context).get_platform();
        context
            .find::<PrimaryScrollScope>()
            .is_some_and(|scope| scope.accepts(platform, axis))
    }
}

impl From<PrimaryScrollController> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PrimaryScrollController) -> Self {
        let scope = PrimaryScrollScope {
            controller: Some(value.controller.clone()),
            outgoing: None,
            platforms: value.automatically_inherit_for_platforms,
            axis: value.scroll_direction,
        };
        // Keep the original raw environment value for existing direct readers.
        let child = Widget::environment_scope(value.controller, value.child);
        Widget::environment_scope(scope, child)
    }
}

fn default_primary_scroll_platforms() -> Rc<[TargetPlatform]> {
    Rc::from([
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ])
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PrimaryScrollScope {
    pub(crate) controller: Option<ScrollController>,
    /// A fading-out entry can yield its primary attachment before layout.
    pub(crate) outgoing: Option<Rc<OutgoingPrimaryScrollPosition>>,
    platforms: Rc<[TargetPlatform]>,
    axis: Option<Axis>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct OutgoingPrimaryScrollPosition {
    pub(crate) from: ScrollController,
    pub(crate) local: ScrollController,
}

impl PrimaryScrollScope {
    /// Resolved for a viewport lease; public scope lookup still returns the
    /// original shared controller during a cross-fade.
    pub(crate) fn position_controller(&self) -> Option<&ScrollController> {
        self.outgoing
            .as_ref()
            .map(|motion| &motion.local)
            .or(self.controller.as_ref())
    }

    pub(crate) fn accepts(&self, platform: TargetPlatform, axis: Axis) -> bool {
        self.controller.is_some() && self.axis == Some(axis) && self.platforms.contains(&platform)
    }
}

/// Effective scheduling policy of a widget subtree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TickerModeData {
    pub enabled: bool,
    pub force_frames: bool,
}

impl TickerModeData {
    /// The values outside any TickerMode scope.
    pub const FALLBACK: Self = Self {
        enabled: true,
        force_frames: false,
    };
}

impl Default for TickerModeData {
    fn default() -> Self {
        Self::FALLBACK
    }
}

/// A read-only notification handle for both retained ticker policy values.
#[derive(Clone)]
pub struct TickerModeValuesNotifier(Rc<TickerModeNotifications>);

impl TickerModeValuesNotifier {
    #[must_use]
    pub fn value(&self) -> TickerModeData {
        self.0.current.get()
    }

    /// Calls the listener after a frame that changed the effective policy.
    pub fn add_listener(
        &self,
        listener: impl Fn() + 'static,
    ) -> incular_core::reactivity::Subscription {
        self.0
            .values
            .get_or_init(Default::default)
            .subscribe((), listener)
    }
}

/// The enabled-only form of a retained ticker policy notification handle.
#[derive(Clone)]
pub struct TickerModeEnabledNotifier(Rc<TickerModeNotifications>);

impl TickerModeEnabledNotifier {
    #[must_use]
    pub fn value(&self) -> bool {
        self.0.current.get().enabled
    }

    /// Observes enabled changes; a force-frames-only change is not reported.
    pub fn add_listener(
        &self,
        listener: impl Fn() + 'static,
    ) -> incular_core::reactivity::Subscription {
        self.0
            .enabled
            .get_or_init(Default::default)
            .subscribe((), listener)
    }
}

#[derive(Default)]
struct TickerModeNotifications {
    current: Cell<TickerModeData>,
    delivered: Cell<TickerModeData>,
    initialised: Cell<bool>,
    detached: Cell<bool>,
    pending: Cell<bool>,
    values: OnceCell<incular_core::reactivity::DependencySource>,
    enabled: OnceCell<incular_core::reactivity::DependencySource>,
}

impl TickerModeNotifications {
    fn update(self: &Rc<Self>, current: TickerModeData) {
        let previous = self.current.replace(current);
        if !self.initialised.replace(true)
            || (self.values.get().is_none() && self.enabled.get().is_none())
        {
            self.delivered.set(current);
            return;
        }
        if previous == current || self.pending.replace(true) {
            return;
        }
        // Values must be available during layout, but application callbacks
        // must not mutate the retained tree in the middle of reconciliation.
        let weak = Rc::downgrade(self);
        incular_animation::scheduler::add_post_frame_callback(move |_| {
            let Some(state) = weak.upgrade() else { return };
            state.pending.set(false);
            if state.detached.get() {
                return;
            }
            let current = state.current.get();
            let previous = state.delivered.replace(current);
            if previous != current
                && let Some(values) = state.values.get()
            {
                values.notify();
            }
            if previous.enabled != current.enabled
                && let Some(enabled) = state.enabled.get()
            {
                enabled.notify();
            }
        });
    }
}

struct MountedTickerMode(Rc<TickerModeNotifications>);

impl crate::tree::RetainedState for MountedTickerMode {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl Drop for MountedTickerMode {
    fn drop(&mut self) {
        self.0.detached.set(true);
    }
}

thread_local! {
    static FALLBACK_TICKER_NOTIFICATIONS: Rc<TickerModeNotifications> = Rc::default();
}

/// Flutter's `TickerMode`: controls the scheduling of tickers in its
/// subtree. Disabled tickers keep time but stop ticking. Enabled values
/// combine with AND; force-frames values combine with OR.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct TickerMode {
    enabled: bool,
    #[builder(default)]
    force_frames: bool,
    #[builder(setter(into))]
    child: Widget,
}

impl TickerMode {
    #[must_use]
    pub fn new(enabled: bool, child: impl Into<Widget>) -> Self {
        Self {
            enabled,
            force_frames: false,
            child: child.into(),
        }
    }

    /// Starts with the enclosing policy; optionally add a local constraint
    /// with [Self::enabled] or [Self::force_frames].
    #[must_use]
    pub fn merge(child: impl Into<Widget>) -> Self {
        Self::new(true, child)
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Requests frames even on a suspended app when an active descendant
    /// ticker needs them. This cannot unmute a disabled ticker.
    #[must_use]
    pub fn force_frames(mut self, force_frames: bool) -> Self {
        self.force_frames = force_frames;
        self
    }

    /// Whether tickers under `context` are enabled.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> bool {
        context.ticker_mode_enabled()
    }

    /// Reads both effective values without requiring a local TickerMode.
    #[must_use]
    pub fn values_of(context: &BuildContext<'_>) -> TickerModeData {
        TickerModeData {
            enabled: context.ticker_mode_enabled(),
            force_frames: context.ticker_mode_force_frames(),
        }
    }

    /// Applies the inherited policy in the provider owner's build.
    /// Call again on dependency changes so retained tickers follow moves
    /// between enabled and disabled scopes.
    pub fn apply_to_provider(
        context: &BuildContext<'_>,
        provider: &incular_animation::TickerProvider,
    ) {
        let policy = Self::values_of(context);
        provider.set_frame_policy(!policy.enabled, policy.force_frames);
    }

    fn notifications(context: &BuildContext<'_>) -> Rc<TickerModeNotifications> {
        context
            .find::<Rc<TickerModeNotifications>>()
            .unwrap_or_else(|| FALLBACK_TICKER_NOTIFICATIONS.with(Rc::clone))
    }

    /// Gets the nearest mounted policy without subscribing this build.
    #[must_use]
    pub fn get_values_notifier(context: &BuildContext<'_>) -> TickerModeValuesNotifier {
        TickerModeValuesNotifier(Self::notifications(context))
    }

    /// Gets the enabled-only notification handle without subscribing the build.
    #[must_use]
    pub fn get_notifier(context: &BuildContext<'_>) -> TickerModeEnabledNotifier {
        TickerModeEnabledNotifier(Self::notifications(context))
    }
}

/// A local gate, inherited through explicit TickerMode or Visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TickerModeScope {
    pub(crate) enabled: bool,
    pub(crate) force_frames: bool,
}

impl TickerModeScope {
    pub(crate) const fn visibility(enabled: bool) -> Self {
        Self {
            enabled,
            force_frames: false,
        }
    }
}

impl From<TickerMode> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TickerMode) -> Self {
        let local = TickerModeScope {
            enabled: value.enabled,
            force_frames: value.force_frames,
        };
        Widget::mount_scoped_builder(
            |_| MountedTickerMode(Rc::default()),
            move |mounted, context| {
                let upstream = TickerMode::values_of(context);
                mounted.0.update(TickerModeData {
                    enabled: local.enabled && upstream.enabled,
                    force_frames: local.force_frames || upstream.force_frames,
                });
                Widget::environment_scope(
                    local,
                    Widget::environment_scope(mounted.0.clone(), value.child.clone()),
                )
            },
        )
    }
}

/// Tracks the sensitivity requests contributed by a retained widget subtree.
///
/// Flutter resolves multiple [`SensitiveContent`] widgets by priority rather
/// than by nearest-ancestor shadowing: any `Sensitive` request wins, then any
/// `AutoSensitive` request, then `NotSensitive`.  The runtime takes a snapshot
/// of this value at its window boundary and emits one normalized platform
/// command when that snapshot changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensitiveContentHost {
    sensitive_count: usize,
    auto_sensitive_count: usize,
    not_sensitive_count: usize,
    fallback: ContentSensitivity,
}

impl Default for SensitiveContentHost {
    fn default() -> Self {
        Self::new()
    }
}

impl SensitiveContentHost {
    /// Creates an empty host whose neutral fallback is `NotSensitive`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sensitive_count: 0,
            auto_sensitive_count: 0,
            not_sensitive_count: 0,
            fallback: ContentSensitivity::NotSensitive,
        }
    }

    /// Creates an empty host with an explicit policy to restore after its last
    /// sensitive-content registration is removed.
    #[must_use]
    pub const fn with_fallback(fallback: ContentSensitivity) -> Self {
        Self {
            fallback,
            ..Self::new()
        }
    }

    /// Registers one retained [`SensitiveContent`] request.
    pub fn register(&mut self, sensitivity: ContentSensitivity) {
        match sensitivity {
            ContentSensitivity::Sensitive => self.sensitive_count += 1,
            ContentSensitivity::AutoSensitive => self.auto_sensitive_count += 1,
            ContentSensitivity::NotSensitive => self.not_sensitive_count += 1,
        }
    }

    /// Removes one request. Returns `false` when the corresponding count was
    /// already empty, keeping stale lifecycle notifications harmless.
    pub fn unregister(&mut self, sensitivity: ContentSensitivity) -> bool {
        let count = match sensitivity {
            ContentSensitivity::Sensitive => &mut self.sensitive_count,
            ContentSensitivity::AutoSensitive => &mut self.auto_sensitive_count,
            ContentSensitivity::NotSensitive => &mut self.not_sensitive_count,
        };
        if *count == 0 {
            return false;
        }
        *count -= 1;
        true
    }

    /// Returns the highest-priority request currently registered, or `None`
    /// when no [`SensitiveContent`] widget is mounted.
    #[must_use]
    pub const fn calculated_content_sensitivity(&self) -> Option<ContentSensitivity> {
        if self.sensitive_count > 0 {
            Some(ContentSensitivity::Sensitive)
        } else if self.auto_sensitive_count > 0 {
            Some(ContentSensitivity::AutoSensitive)
        } else if self.not_sensitive_count > 0 {
            Some(ContentSensitivity::NotSensitive)
        } else {
            None
        }
    }

    /// Returns the policy that should be active at a window boundary,
    /// including the configured fallback when no widget is registered.
    #[must_use]
    pub const fn effective_content_sensitivity(&self) -> ContentSensitivity {
        match self.calculated_content_sensitivity() {
            Some(sensitivity) => sensitivity,
            None => self.fallback,
        }
    }

    /// Returns whether this host currently tracks at least one widget.
    #[must_use]
    pub const fn has_widgets(&self) -> bool {
        self.sensitive_count > 0 || self.auto_sensitive_count > 0 || self.not_sensitive_count > 0
    }

    /// Returns the number of registrations for one sensitivity value.
    #[must_use]
    pub const fn count(&self, sensitivity: ContentSensitivity) -> usize {
        match sensitivity {
            ContentSensitivity::Sensitive => self.sensitive_count,
            ContentSensitivity::AutoSensitive => self.auto_sensitive_count,
            ContentSensitivity::NotSensitive => self.not_sensitive_count,
        }
    }
}

/// A snapshot of a typed inherited value and its retained provider identity.
/// Reading a provider does not subscribe to changes in it.
#[derive(Clone, Debug)]
pub struct InheritedProvider<T> {
    owner: InheritedOwner,
    value: Rc<T>,
}

impl<T> InheritedProvider<T> {
    pub(crate) fn new((owner, value): (InheritedOwner, Rc<T>)) -> Self {
        Self { owner, value }
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    pub(crate) const fn owner(&self) -> &InheritedOwner {
        &self.owner
    }

    /// True when the snapshots came from the same mounted provider, even
    /// if its value has changed since the first lookup.
    #[must_use]
    pub fn same_provider(&self, other: &Self) -> bool {
        self.owner == other.owner
    }
}

pub(crate) struct LookupBoundaryScope;

thread_local! {
    static LOOKUP_BOUNDARY_SCOPE: Rc<LookupBoundaryScope> = Rc::new(LookupBoundaryScope);
}

/// Limits ancestor queries that explicitly respect a lookup boundary.
/// Ordinary inherited lookups, such as Directionality, still pass through.
/// Use [Widget::environment_boundary] to isolate the entire environment.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct LookupBoundary {
    #[builder(setter(into))]
    child: Widget,
}

impl LookupBoundary {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }

    #[must_use]
    pub fn child(&self) -> &Widget {
        &self.child
    }

    /// Reads a scope below the nearest boundary without subscribing.
    #[must_use]
    pub fn lookup<T: Any + Clone>(context: &BuildContext<'_>) -> Option<T> {
        Self::provider::<T>(context).map(|provider| provider.value().clone())
    }

    /// Reads the nearest retained provider below the boundary, without
    /// subscribing to changes in the provider.
    #[must_use]
    pub fn provider<T: Any>(context: &BuildContext<'_>) -> Option<InheritedProvider<T>> {
        context.provider_below_lookup_boundary()
    }

    /// Reads the outermost retained provider below the nearest boundary,
    /// without registering a dependency on it.
    #[must_use]
    pub fn root_provider<T: Any>(context: &BuildContext<'_>) -> Option<InheritedProvider<T>> {
        context.root_provider_below_lookup_boundary()
    }

    /// Reads and subscribes to the nearest matching value below the boundary.
    #[must_use]
    pub fn depend_on<T: Any + Clone>(context: &BuildContext<'_>) -> Option<T> {
        context.depend_below_lookup_boundary()
    }

    /// Visits ancestors up to and including the nearest lookup boundary.
    /// Returning false stops sooner.
    pub fn visit_ancestor_elements(
        context: &BuildContext<'_>,
        visitor: impl FnMut(crate::tree::ElementId, &Widget) -> bool,
    ) {
        context.visit_ancestors(true, visitor);
    }

    /// Visits only direct child elements that are not lookup boundaries.
    pub fn visit_child_elements(
        context: &BuildContext<'_>,
        visitor: impl FnMut(crate::tree::ElementId, &Widget),
    ) {
        context.visit_children(true, visitor);
    }

    /// Finds the nearest matching ancestor, including the boundary itself
    /// if it matches. This does not register a dependency.
    pub fn find_ancestor_widget(
        context: &BuildContext<'_>,
        matches: impl FnMut(&Widget) -> bool,
    ) -> Option<(crate::tree::ElementId, Widget)> {
        context.find_ancestor(true, matches)
    }

    /// In debug builds, tells whether a lookup boundary hides the nearest
    /// matching ancestor. A matching boundary is itself visible.
    ///
    /// # Panics
    /// Panics when debug assertions are disabled.
    #[must_use]
    pub fn debug_is_hiding_ancestor_widget(
        context: &BuildContext<'_>,
        mut matches: impl FnMut(&Widget) -> bool,
    ) -> bool {
        context.boundary_hides_ancestor(|_, widget| matches(widget))
    }

    /// Finds the nearest mounted state of this type before the boundary.
    #[must_use]
    pub fn find_ancestor_state<T: Any>(
        context: &BuildContext<'_>,
    ) -> Option<crate::MountedState<T>> {
        context.find_state_ancestor(true, false)
    }

    /// Finds the furthest mounted state of this type before the boundary.
    #[must_use]
    pub fn find_root_ancestor_state<T: Any>(
        context: &BuildContext<'_>,
    ) -> Option<crate::MountedState<T>> {
        context.find_state_ancestor(true, true)
    }

    /// Finds the nearest matching render object before the boundary.
    pub fn find_ancestor_render_object(
        context: &BuildContext<'_>,
        matches: impl FnMut(&crate::tree::RenderKind) -> bool,
    ) -> Option<crate::tree::RenderObjectId> {
        context.find_render_ancestor(true, matches)
    }

    /// Whether the boundary hides the nearest mounted state of this type.
    ///
    /// # Panics
    /// Panics when debug assertions are disabled.
    #[must_use]
    pub fn debug_is_hiding_ancestor_state<T: Any>(context: &BuildContext<'_>) -> bool {
        context.boundary_hides_ancestor(|_, widget| widget.mounted_state::<T>().is_some())
    }

    /// Whether the boundary hides the nearest matching render object.
    ///
    /// # Panics
    /// Panics when debug assertions are disabled.
    #[must_use]
    pub fn debug_is_hiding_ancestor_render_object(
        context: &BuildContext<'_>,
        matches: impl FnMut(&crate::tree::RenderKind) -> bool,
    ) -> bool {
        context.boundary_hides_render_ancestor(matches)
    }

    /// In debug builds, tells whether a provider exists but is hidden by the
    /// nearest lookup boundary. An absent or unhidden provider returns false.
    #[must_use]
    pub fn debug_is_hiding_provider<T: Any>(context: &BuildContext<'_>) -> bool {
        cfg!(debug_assertions)
            && context.inherited_provider::<T>().is_some()
            && Self::provider::<T>(context).is_none()
    }
}

impl From<LookupBoundary> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: LookupBoundary) -> Self {
        LOOKUP_BOUNDARY_SCOPE
            .with(|scope| Widget::shared_environment_scope(scope.clone(), value.child))
    }
}

/// Native policy state relevant to sensitive child materialization.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentSensitivityDelivery {
    /// No native protection is managed on this window.
    #[default]
    Unmanaged,
    /// A supporting host's last successfully applied policy, if it is known.
    Managed {
        applied: Option<ContentSensitivity>,
        pending: Option<ContentSensitivity>,
    },
}

/// Requests protection from window sharing and recording on supporting hosts.
///
/// The child stays unmounted until a required native policy is applied.
/// Hosts that cannot enforce capture protection may show the child without
/// protection; this setting does not control diagnostic access.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct SensitiveContent {
    #[builder(default = ContentSensitivity::Sensitive)]
    sensitivity: ContentSensitivity,
    #[builder(setter(into))]
    child: Widget,
}

impl SensitiveContent {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            sensitivity: ContentSensitivity::Sensitive,
            child: child.into(),
        }
    }

    /// Creates a scope with Flutter's explicit sensitivity policy.
    #[must_use]
    pub fn with_sensitivity(sensitivity: ContentSensitivity, child: impl Into<Widget>) -> Self {
        Self {
            sensitivity,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn sensitivity(&self) -> ContentSensitivity {
        self.sensitivity
    }

    /// Compatibility setter for the original Incular boolean surface.
    /// `true` maps to `Sensitive`; `false` maps to `NotSensitive`.
    #[must_use]
    pub fn sensitive(mut self, sensitive: bool) -> Self {
        self.sensitivity = if sensitive {
            ContentSensitivity::Sensitive
        } else {
            ContentSensitivity::NotSensitive
        };
        self
    }
}

impl From<SensitiveContent> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SensitiveContent) -> Self {
        Widget::environment_scope(value.sensitivity, value.child)
    }
}

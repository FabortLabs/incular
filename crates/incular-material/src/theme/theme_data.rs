//! Material theme aggregation, inheritance, and transition data.

use incular_config::Brightness;
use incular_controls::{ButtonStyle, ControlTheme, SplashFactory};
use incular_core::Color;
use incular_widgets::internal::AnimationRetargetBridge;
use incular_widgets::{AnimationController, BorderRadius, BuildContext, Widget};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;
use typed_builder::TypedBuilder;

use super::components::*;
use super::helpers::alpha;
use crate::inputs::InputDecorationThemeData;
use crate::surfaces::{MaterialTapTargetSize, VisualDensity};

/// Platform policy used by Material adaptive components. Defaults to the
/// host platform, as Flutter's `ThemeData.platform` defaults to
/// `defaultTargetPlatform`.
pub use incular_config::TargetPlatform;

/// Marker trait for application-defined theme extensions.
pub trait ThemeExtension: Clone + fmt::Debug + PartialEq + 'static {
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

/// Animation/page-transition policy. It is intentionally data-only; the
/// runtime owns controllers and frame scheduling.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
pub struct PageTransitionsTheme {
    #[builder(default)]
    pub duration: Duration,
    #[builder(default)]
    pub reduced_motion: bool,
    /// Flutter `PageTransitionsTheme.builders`: the transition each platform
    /// plays for page routes.
    #[builder(default)]
    pub builders: crate::PageTransitionBuilders,
}

impl PageTransitionsTheme {
    /// The route transition of a Material page route (Flutter's
    /// `MaterialPageRoute` through `PageTransitionsTheme.buildTransitions`)
    /// on `platform`, with `surface` as the transition background. Reduced
    /// motion presents routes without a transition.
    #[must_use]
    pub fn route_transition(
        &self,
        platform: TargetPlatform,
        surface: Color,
    ) -> incular_navigation::RouteTransition {
        if self.reduced_motion {
            return incular_navigation::RouteTransition::None;
        }
        self.builders
            .for_platform(platform)
            .route_transition(surface)
    }
}

/// Core Material policy and typography.
#[derive(Clone, Debug, PartialEq)]
pub struct CoreThemeData {
    pub brightness: Brightness,
    pub color_scheme: ColorScheme,
    pub text_theme: TextTheme,
    pub primary_text_theme: TextTheme,
    /// Shared by the themes that keep Material's own typography.
    pub typography: Rc<Typography>,
    pub use_material3: bool,
    pub visual_density: VisualDensity,
    pub material_tap_target_size: MaterialTapTargetSize,
    pub platform: TargetPlatform,
    pub page_transitions_theme: PageTransitionsTheme,
    pub splash_factory: SplashFactory,
    pub apply_elevation_overlay_color: bool,
}

/// Legacy color aliases retained for Flutter-compatible Material APIs.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyThemeColors {
    pub canvas_color: Color,
    pub card_color: Color,
    pub disabled_color: Color,
    pub divider_color: Color,
    pub focus_color: Color,
    pub highlight_color: Color,
    pub hint_color: Color,
    pub hover_color: Color,
    pub primary_color: Color,
    pub primary_color_dark: Color,
    pub primary_color_light: Color,
    pub scaffold_background_color: Color,
    pub secondary_header_color: Color,
    pub shadow_color: Color,
    pub splash_color: Color,
    pub unselected_widget_color: Color,
    pub dialog_background_color: Color,
    pub indicator_color: Color,
}

/// Application-defined theme extension and adaptation payloads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeExtensions {
    /// Optional Cupertino bridge payload. The Cupertino crate is deliberately
    /// not a dependency of Material, so applications can carry an opaque
    /// extension value here and let the platform adapter interpret it.
    pub cupertino_override_theme: Option<ThemeExtensionValue>,
    /// Application-defined adaptive policies keyed by their Rust type name.
    pub adaptation_map: BTreeMap<String, ThemeExtensionValue>,
    pub extensions: BTreeMap<String, ThemeExtensionValue>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconAndInputThemes {
    pub icon_theme: IconThemeData,
    pub primary_icon_theme: IconThemeData,
    pub input_decoration_theme: InputDecorationThemeData,
    pub action_icon_theme: Option<ActionIconThemeData>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonComponentThemes {
    pub button_theme: ButtonThemeData,
    pub elevated_button_theme: ElevatedButtonThemeData,
    pub filled_button_theme: FilledButtonThemeData,
    pub floating_action_button_theme: FloatingActionButtonThemeData,
    pub icon_button_theme: IconButtonThemeData,
    pub outlined_button_theme: OutlinedButtonThemeData,
    pub segmented_button_theme: SegmentedButtonThemeData,
    pub text_button_theme: TextButtonThemeData,
    pub toggle_buttons_theme: ToggleButtonsThemeData,
    pub button_bar_theme: Option<ButtonBarThemeData>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigationComponentThemes {
    pub app_bar_theme: AppBarThemeData,
    pub bottom_app_bar_theme: BottomAppBarThemeData,
    pub bottom_navigation_bar_theme: BottomNavigationBarThemeData,
    pub drawer_theme: DrawerThemeData,
    pub navigation_bar_theme: NavigationBarThemeData,
    pub navigation_drawer_theme: NavigationDrawerThemeData,
    pub navigation_rail_theme: NavigationRailThemeData,
    pub tab_bar_theme: crate::navigation::TabBarThemeData,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionControlThemes {
    pub checkbox_theme: CheckboxThemeData,
    pub radio_theme: RadioThemeData,
    pub slider_theme: crate::material_selection::SliderThemeData,
    pub switch_theme: SwitchThemeData,
    pub text_selection_theme: TextSelectionThemeData,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceComponentThemes {
    pub badge_theme: BadgeThemeData,
    pub banner_theme: BannerThemeData,
    pub bottom_sheet_theme: BottomSheetThemeData,
    pub card_theme: CardThemeData,
    pub carousel_view_theme: CarouselViewThemeData,
    pub chip_theme: ChipThemeData,
    pub dialog_theme: DialogThemeData,
    pub divider_theme: DividerThemeData,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContentComponentThemes {
    pub data_table_theme: DataTableThemeData,
    pub date_picker_theme: DatePickerThemeData,
    pub expansion_tile_theme: ExpansionTileThemeData,
    pub list_tile_theme: ListTileThemeData,
    pub search_bar_theme: SearchBarThemeData,
    pub search_view_theme: SearchViewThemeData,
    pub time_picker_theme: TimePickerThemeData,
    pub tooltip_theme: TooltipThemeData,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuComponentThemes {
    pub dropdown_menu_theme: crate::menus::DropdownMenuThemeData,
    pub menu_bar_theme: MenuBarThemeData,
    pub menu_button_theme: MenuButtonThemeData,
    pub menu_theme: crate::menus::MenuThemeData,
    pub popup_menu_theme: crate::menus::PopupMenuThemeData,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackComponentThemes {
    pub progress_indicator_theme: crate::feedback::ProgressIndicatorThemeData,
    pub snack_bar_theme: SnackBarThemeData,
}

#[derive(Clone, Debug, PartialEq)]
struct ThemeDataInner {
    core: Rc<CoreThemeData>,
    colors: Rc<LegacyThemeColors>,
    control_theme: Rc<ControlTheme>,
    extensions: Rc<ThemeExtensions>,
    icons_and_input: Rc<IconAndInputThemes>,
    buttons: Rc<ButtonComponentThemes>,
    navigation: Rc<NavigationComponentThemes>,
    selection_controls: Rc<SelectionControlThemes>,
    surfaces: Rc<SurfaceComponentThemes>,
    content: Rc<ContentComponentThemes>,
    menus: Rc<MenuComponentThemes>,
    feedback: Rc<FeedbackComponentThemes>,
}

/// Central Material theme. The public value is a cheap shared handle; coherent
/// subgroups use copy-on-write when deriving a modified theme.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeData {
    inner: Rc<ThemeDataInner>,
}

/// The fields that are most commonly changed when deriving a theme.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
#[builder(field_defaults(default, setter(strip_option, into)))]
pub struct ThemeDataPatch {
    pub brightness: Option<Brightness>,
    pub cupertino_override_theme: Option<ThemeExtensionValue>,
    pub adaptation_map: Option<BTreeMap<String, ThemeExtensionValue>>,
    pub color_scheme: Option<ColorScheme>,
    pub text_theme: Option<TextTheme>,
    pub primary_text_theme: Option<TextTheme>,
    pub icon_theme: Option<IconThemeData>,
    pub primary_icon_theme: Option<IconThemeData>,
    pub text_selection_theme: Option<TextSelectionThemeData>,
    pub use_material3: Option<bool>,
    pub visual_density: Option<VisualDensity>,
    pub material_tap_target_size: Option<MaterialTapTargetSize>,
    pub platform: Option<TargetPlatform>,
    pub page_transitions_theme: Option<PageTransitionsTheme>,
    pub splash_factory: Option<SplashFactory>,
    pub input_decoration_theme: Option<InputDecorationThemeData>,
    pub badge_theme: Option<BadgeThemeData>,
    pub app_bar_theme: Option<AppBarThemeData>,
    pub bottom_app_bar_theme: Option<BottomAppBarThemeData>,
    pub bottom_navigation_bar_theme: Option<BottomNavigationBarThemeData>,
    pub card_theme: Option<CardThemeData>,
    pub checkbox_theme: Option<CheckboxThemeData>,
    pub dialog_theme: Option<DialogThemeData>,
    pub divider_theme: Option<DividerThemeData>,
    pub drawer_theme: Option<DrawerThemeData>,
    pub dropdown_menu_theme: Option<crate::menus::DropdownMenuThemeData>,
    pub elevated_button_theme: Option<ElevatedButtonThemeData>,
    pub filled_button_theme: Option<FilledButtonThemeData>,
    pub floating_action_button_theme: Option<FloatingActionButtonThemeData>,
    pub icon_button_theme: Option<IconButtonThemeData>,
    pub list_tile_theme: Option<ListTileThemeData>,
    pub menu_bar_theme: Option<MenuBarThemeData>,
    pub menu_button_theme: Option<MenuButtonThemeData>,
    pub menu_theme: Option<crate::menus::MenuThemeData>,
    pub navigation_bar_theme: Option<NavigationBarThemeData>,
    pub navigation_drawer_theme: Option<NavigationDrawerThemeData>,
    pub navigation_rail_theme: Option<NavigationRailThemeData>,
    pub outlined_button_theme: Option<OutlinedButtonThemeData>,
    pub popup_menu_theme: Option<crate::menus::PopupMenuThemeData>,
    pub progress_indicator_theme: Option<crate::feedback::ProgressIndicatorThemeData>,
    pub radio_theme: Option<RadioThemeData>,
    pub slider_theme: Option<crate::material_selection::SliderThemeData>,
    pub snack_bar_theme: Option<SnackBarThemeData>,
    pub switch_theme: Option<SwitchThemeData>,
    pub tab_bar_theme: Option<crate::navigation::TabBarThemeData>,
    pub text_button_theme: Option<TextButtonThemeData>,
    pub tooltip_theme: Option<TooltipThemeData>,
    pub button_bar_theme: Option<Option<ButtonBarThemeData>>,
}

impl ThemeData {
    /// Flutter's `ThemeData.estimateBrightnessForColor`: a color is light when
    /// the square of its WCAG relative luminance plus 0.05 exceeds 0.15. The
    /// higher-than-WCAG threshold biases toward light text, as Flutter does.
    #[must_use]
    pub fn estimate_brightness_for_color(color: Color) -> Brightness {
        let luminance = relative_luminance(color);
        if (luminance + 0.05) * (luminance + 0.05) > 0.15 {
            Brightness::Light
        } else {
            Brightness::Dark
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self::from_color_scheme(ColorScheme::light())
    }

    #[must_use]
    pub fn dark() -> Self {
        Self::from_color_scheme(ColorScheme::dark())
    }

    /// The default light theme, built once per thread. Components fall back
    /// to it when no `Theme` is installed above them, on every build.
    #[must_use]
    pub fn light_shared() -> Rc<Self> {
        thread_local! {
            static LIGHT: RefCell<Option<Rc<ThemeData>>> = const { RefCell::new(None) };
        }
        LIGHT.with_borrow_mut(|theme| shared_default(theme, ColorScheme::light))
    }

    /// The default dark theme, built once per thread.
    #[must_use]
    pub fn dark_shared() -> Rc<Self> {
        thread_local! {
            static DARK: RefCell<Option<Rc<ThemeData>>> = const { RefCell::new(None) };
        }
        DARK.with_borrow_mut(|theme| shared_default(theme, ColorScheme::dark))
    }

    #[must_use]
    pub fn fallback() -> Self {
        Self::light()
    }

    #[must_use]
    pub fn from_seed(seed_color: Color) -> Self {
        Self::from_color_scheme(ColorScheme::from_seed(seed_color))
    }

    #[must_use]
    pub fn from_seed_shared(seed_color: Color) -> Rc<Self> {
        Self::from_color_scheme_shared(ColorScheme::from_seed(seed_color))
    }

    #[must_use]
    pub fn from_color_scheme_shared(color_scheme: ColorScheme) -> Rc<Self> {
        Rc::new(Self::from_color_scheme(color_scheme))
    }

    #[must_use]
    pub fn from_color_scheme(color_scheme: ColorScheme) -> Self {
        Self {
            inner: Rc::new(defaults_from_color_scheme(color_scheme)),
        }
    }

    #[must_use]
    pub fn core(&self) -> &CoreThemeData {
        &self.inner.core
    }

    /// The theme around `context`, or the default light theme without a
    /// `MaterialApp` or [`Theme`] above it, as Flutter's `Theme.of`.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Theme::of(context).unwrap_or_default()
    }

    /// Flutter's `ThemeData.colorScheme`.
    #[must_use]
    pub fn color_scheme(&self) -> &ColorScheme {
        &self.core().color_scheme
    }

    /// Flutter's `ThemeData.textTheme`.
    #[must_use]
    pub fn text_theme(&self) -> &TextTheme {
        &self.core().text_theme
    }

    /// The transition of a Material page route under this theme: Flutter's
    /// `MaterialPageRoute.buildTransitions`, picking the theme's builder for
    /// its platform. Push a route with it as the route's transition.
    #[must_use]
    pub fn page_route_transition(&self) -> incular_navigation::RouteTransition {
        let core = self.core();
        core.page_transitions_theme
            .route_transition(core.platform, core.color_scheme.surface)
    }

    pub(crate) fn core_shared(&self) -> Rc<CoreThemeData> {
        self.inner.core.clone()
    }

    #[must_use]
    pub fn colors(&self) -> &LegacyThemeColors {
        &self.inner.colors
    }

    pub(crate) fn colors_shared(&self) -> Rc<LegacyThemeColors> {
        self.inner.colors.clone()
    }

    #[must_use]
    pub fn extensions(&self) -> &ThemeExtensions {
        &self.inner.extensions
    }

    #[must_use]
    pub fn icons_and_input(&self) -> &IconAndInputThemes {
        &self.inner.icons_and_input
    }

    pub(crate) fn icons_and_input_shared(&self) -> Rc<IconAndInputThemes> {
        self.inner.icons_and_input.clone()
    }

    #[must_use]
    pub fn buttons(&self) -> &ButtonComponentThemes {
        &self.inner.buttons
    }

    pub(crate) fn buttons_shared(&self) -> Rc<ButtonComponentThemes> {
        self.inner.buttons.clone()
    }

    #[must_use]
    pub fn navigation(&self) -> &NavigationComponentThemes {
        &self.inner.navigation
    }

    pub(crate) fn navigation_shared(&self) -> Rc<NavigationComponentThemes> {
        self.inner.navigation.clone()
    }

    #[must_use]
    pub fn selection_controls(&self) -> &SelectionControlThemes {
        &self.inner.selection_controls
    }

    pub(crate) fn selection_controls_shared(&self) -> Rc<SelectionControlThemes> {
        self.inner.selection_controls.clone()
    }

    #[must_use]
    pub fn surfaces(&self) -> &SurfaceComponentThemes {
        &self.inner.surfaces
    }

    pub(crate) fn surfaces_shared(&self) -> Rc<SurfaceComponentThemes> {
        self.inner.surfaces.clone()
    }

    #[must_use]
    pub fn content(&self) -> &ContentComponentThemes {
        &self.inner.content
    }

    pub(crate) fn content_shared(&self) -> Rc<ContentComponentThemes> {
        self.inner.content.clone()
    }

    #[must_use]
    pub fn menus(&self) -> &MenuComponentThemes {
        &self.inner.menus
    }

    pub(crate) fn menus_shared(&self) -> Rc<MenuComponentThemes> {
        self.inner.menus.clone()
    }

    #[must_use]
    pub fn feedback(&self) -> &FeedbackComponentThemes {
        &self.inner.feedback
    }

    pub(crate) fn feedback_shared(&self) -> Rc<FeedbackComponentThemes> {
        self.inner.feedback.clone()
    }

    #[must_use]
    pub fn copy_with(mut self, patch: ThemeDataPatch) -> Self {
        let global_control_projection_changed = patch.brightness.is_some()
            || patch.color_scheme.is_some()
            || patch.text_theme.is_some()
            || patch.primary_text_theme.is_some()
            || patch.use_material3.is_some()
            || patch.visual_density.is_some()
            || patch.material_tap_target_size.is_some()
            || patch.platform.is_some()
            || patch.page_transitions_theme.is_some()
            || patch.splash_factory.is_some();
        let inner = Rc::make_mut(&mut self.inner);
        if global_control_projection_changed {
            let core = Rc::make_mut(&mut inner.core);
            if let Some(value) = patch.brightness {
                core.brightness = value;
            }
            if let Some(value) = patch.color_scheme {
                core.brightness = value.brightness;
                core.color_scheme = value;
                inner.colors = default_legacy_colors(value);
            }
            if let Some(value) = patch.text_theme {
                core.text_theme = value;
            }
            if let Some(value) = patch.primary_text_theme {
                core.primary_text_theme = value;
            }
            if let Some(value) = patch.use_material3 {
                core.use_material3 = value;
            }
            if let Some(value) = patch.visual_density {
                core.visual_density = value;
            }
            if let Some(value) = patch.material_tap_target_size {
                core.material_tap_target_size = value;
            }
            if let Some(value) = patch.platform {
                core.platform = value;
            }
            if let Some(value) = patch.page_transitions_theme {
                core.page_transitions_theme = value;
            }
            if let Some(value) = patch.splash_factory {
                core.splash_factory = value;
            }
        }
        if patch.cupertino_override_theme.is_some() || patch.adaptation_map.is_some() {
            let extensions = Rc::make_mut(&mut inner.extensions);
            if let Some(value) = patch.cupertino_override_theme {
                extensions.cupertino_override_theme = Some(value);
            }
            if let Some(value) = patch.adaptation_map {
                extensions.adaptation_map = value;
            }
        }
        if patch.icon_theme.is_some()
            || patch.primary_icon_theme.is_some()
            || patch.input_decoration_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.icons_and_input);
            if let Some(value) = patch.icon_theme {
                group.icon_theme = value;
            }
            if let Some(value) = patch.primary_icon_theme {
                group.primary_icon_theme = value;
            }
            if let Some(value) = patch.input_decoration_theme {
                group.input_decoration_theme = value;
            }
        }
        if patch.elevated_button_theme.is_some()
            || patch.filled_button_theme.is_some()
            || patch.floating_action_button_theme.is_some()
            || patch.icon_button_theme.is_some()
            || patch.outlined_button_theme.is_some()
            || patch.text_button_theme.is_some()
            || patch.button_bar_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.buttons);
            set_if_some(
                &mut group.elevated_button_theme,
                patch.elevated_button_theme,
            );
            set_if_some(&mut group.filled_button_theme, patch.filled_button_theme);
            set_if_some(
                &mut group.floating_action_button_theme,
                patch.floating_action_button_theme,
            );
            set_if_some(&mut group.icon_button_theme, patch.icon_button_theme);
            set_if_some(
                &mut group.outlined_button_theme,
                patch.outlined_button_theme,
            );
            set_if_some(&mut group.text_button_theme, patch.text_button_theme);
            set_if_some(&mut group.button_bar_theme, patch.button_bar_theme);
        }
        if patch.app_bar_theme.is_some()
            || patch.bottom_app_bar_theme.is_some()
            || patch.bottom_navigation_bar_theme.is_some()
            || patch.drawer_theme.is_some()
            || patch.navigation_bar_theme.is_some()
            || patch.navigation_drawer_theme.is_some()
            || patch.navigation_rail_theme.is_some()
            || patch.tab_bar_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.navigation);
            set_if_some(&mut group.app_bar_theme, patch.app_bar_theme);
            set_if_some(&mut group.bottom_app_bar_theme, patch.bottom_app_bar_theme);
            set_if_some(
                &mut group.bottom_navigation_bar_theme,
                patch.bottom_navigation_bar_theme,
            );
            set_if_some(&mut group.drawer_theme, patch.drawer_theme);
            set_if_some(&mut group.navigation_bar_theme, patch.navigation_bar_theme);
            set_if_some(
                &mut group.navigation_drawer_theme,
                patch.navigation_drawer_theme,
            );
            set_if_some(
                &mut group.navigation_rail_theme,
                patch.navigation_rail_theme,
            );
            set_if_some(&mut group.tab_bar_theme, patch.tab_bar_theme);
        }
        if patch.checkbox_theme.is_some()
            || patch.radio_theme.is_some()
            || patch.slider_theme.is_some()
            || patch.switch_theme.is_some()
            || patch.text_selection_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.selection_controls);
            set_if_some(&mut group.checkbox_theme, patch.checkbox_theme);
            set_if_some(&mut group.radio_theme, patch.radio_theme);
            set_if_some(&mut group.slider_theme, patch.slider_theme);
            set_if_some(&mut group.switch_theme, patch.switch_theme);
            set_if_some(&mut group.text_selection_theme, patch.text_selection_theme);
        }
        if patch.badge_theme.is_some()
            || patch.card_theme.is_some()
            || patch.dialog_theme.is_some()
            || patch.divider_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.surfaces);
            set_if_some(&mut group.badge_theme, patch.badge_theme);
            set_if_some(&mut group.card_theme, patch.card_theme);
            set_if_some(&mut group.dialog_theme, patch.dialog_theme);
            set_if_some(&mut group.divider_theme, patch.divider_theme);
        }
        if patch.list_tile_theme.is_some() || patch.tooltip_theme.is_some() {
            let group = Rc::make_mut(&mut inner.content);
            if let Some(value) = patch.list_tile_theme {
                group.list_tile_theme = value;
            }
            if let Some(value) = patch.tooltip_theme {
                group.tooltip_theme = value;
            }
        }
        if patch.dropdown_menu_theme.is_some()
            || patch.menu_bar_theme.is_some()
            || patch.menu_button_theme.is_some()
            || patch.menu_theme.is_some()
            || patch.popup_menu_theme.is_some()
        {
            let group = Rc::make_mut(&mut inner.menus);
            set_if_some(&mut group.dropdown_menu_theme, patch.dropdown_menu_theme);
            set_if_some(&mut group.menu_bar_theme, patch.menu_bar_theme);
            set_if_some(&mut group.menu_button_theme, patch.menu_button_theme);
            set_if_some(&mut group.menu_theme, patch.menu_theme);
            set_if_some(&mut group.popup_menu_theme, patch.popup_menu_theme);
        }
        if patch.progress_indicator_theme.is_some() || patch.snack_bar_theme.is_some() {
            let group = Rc::make_mut(&mut inner.feedback);
            if let Some(value) = patch.progress_indicator_theme {
                group.progress_indicator_theme = value;
            }
            if let Some(value) = patch.snack_bar_theme {
                group.snack_bar_theme = value;
            }
        }
        if global_control_projection_changed {
            refresh_control_theme(inner);
        }
        self
    }

    #[must_use]
    pub fn with_color_scheme(mut self, value: ColorScheme) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        let core = Rc::make_mut(&mut inner.core);
        core.brightness = value.brightness;
        core.color_scheme = value;
        inner.colors = default_legacy_colors(value);
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_use_material3(mut self, value: bool) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).use_material3 = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_visual_density(mut self, value: VisualDensity) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).visual_density = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_tap_target_size(mut self, value: MaterialTapTargetSize) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).material_tap_target_size = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_platform(mut self, value: TargetPlatform) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).platform = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_page_transitions_theme(mut self, value: PageTransitionsTheme) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).page_transitions_theme = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_splash_factory(mut self, value: SplashFactory) -> Self {
        let inner = Rc::make_mut(&mut self.inner);
        Rc::make_mut(&mut inner.core).splash_factory = value;
        refresh_control_theme(inner);
        self
    }

    #[must_use]
    pub fn with_input_decoration_theme(mut self, value: InputDecorationThemeData) -> Self {
        Rc::make_mut(&mut Rc::make_mut(&mut self.inner).icons_and_input).input_decoration_theme =
            value;
        self
    }

    #[must_use]
    pub fn with_button_bar_theme(mut self, value: Option<ButtonBarThemeData>) -> Self {
        Rc::make_mut(&mut Rc::make_mut(&mut self.inner).buttons).button_bar_theme = value;
        self
    }

    #[must_use]
    pub fn with_extension(mut self, key: impl Into<String>, value: ThemeExtensionValue) -> Self {
        Rc::make_mut(&mut Rc::make_mut(&mut self.inner).extensions)
            .extensions
            .insert(key.into(), value);
        self
    }

    #[must_use]
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mut result = if t < 0.5 { self.clone() } else { other.clone() };
        let core = Rc::make_mut(&mut Rc::make_mut(&mut result.inner).core);
        core.brightness = if t < 0.5 {
            self.core().brightness
        } else {
            other.core().brightness
        };
        core.color_scheme = self.core().color_scheme.lerp(other.core().color_scheme, t);
        core.text_theme = self.core().text_theme.lerp(&other.core().text_theme, t);
        core.primary_text_theme = self
            .core()
            .primary_text_theme
            .lerp(&other.core().primary_text_theme, t);
        core.visual_density = self
            .core()
            .visual_density
            .lerp(other.core().visual_density, t);
        let scheme = core.color_scheme;
        let inner = Rc::make_mut(&mut result.inner);
        inner.colors = default_legacy_colors(scheme);
        refresh_control_theme(inner);
        result
    }

    /// Converts the Material theme into the existing controls theme. This is
    /// the only bridge from Material defaults to headless control behavior.
    #[must_use]
    pub fn control_theme(&self) -> ControlTheme {
        (*self.inner.control_theme).clone()
    }

    pub(crate) fn control_theme_shared(&self) -> Rc<ControlTheme> {
        self.inner.control_theme.clone()
    }
}

fn build_control_theme(core: &CoreThemeData, colors: &LegacyThemeColors) -> ControlTheme {
    let mut controls = if core.brightness == Brightness::Light {
        ControlTheme::light()
    } else {
        ControlTheme::dark()
    };
    controls = controls.with_palette(incular_controls::ControlColors {
        background: colors.scaffold_background_color,
        surface: core.color_scheme.surface,
        surface_variant: core.color_scheme.surface_container,
        surface_elevated: core.color_scheme.surface_container_high,
        surface_active: core.color_scheme.surface_container_highest,
        foreground: core.color_scheme.on_surface,
        foreground_muted: core.color_scheme.on_surface_variant,
        foreground_disabled: colors.disabled_color,
        accent: core.color_scheme.primary,
        accent_hover: alpha(core.color_scheme.primary, 0.92),
        accent_active: core.color_scheme.primary_container,
        accent_foreground: core.color_scheme.on_primary,
        border: core.color_scheme.outline,
        border_subtle: core.color_scheme.outline_variant,
        border_strong: core.color_scheme.outline,
        hover_overlay: colors.hover_color,
        pressed_overlay: colors.splash_color,
        focus_ring: colors.focus_color,
        selection: alpha(core.color_scheme.primary, 0.24),
        disabled_surface: core.color_scheme.surface_container_highest,
        disabled_foreground: colors.disabled_color,
        error: core.color_scheme.error,
        warning: Color::rgba(160, 100, 0, 255),
        success: Color::rgba(30, 120, 60, 255),
        info: core.color_scheme.primary,
    });
    controls = controls.density(if core.visual_density == VisualDensity::COMPACT {
        incular_controls::ControlDensity::Compact
    } else if core.visual_density == VisualDensity::COMFORTABLE {
        incular_controls::ControlDensity::Comfortable
    } else {
        incular_controls::ControlDensity::Standard
    });
    controls.motion.reduced_motion = core.page_transitions_theme.reduced_motion;
    controls
}

fn refresh_control_theme(inner: &mut ThemeDataInner) {
    inner.control_theme = Rc::new(build_control_theme(&inner.core, &inner.colors));
}

/// The parts of a new theme that its color scheme does not decide. They
/// take some 85 KB, and most themes keep nearly all of them, so every theme
/// of a thread starts from the same ones. Changing a group copies it first.
struct SharedDefaults {
    typography: Rc<Typography>,
    icons_and_input: Rc<IconAndInputThemes>,
    buttons: Rc<ButtonComponentThemes>,
    navigation: Rc<NavigationComponentThemes>,
    selection_controls: Rc<SelectionControlThemes>,
    surfaces: Rc<SurfaceComponentThemes>,
    content: Rc<ContentComponentThemes>,
    menus: Rc<MenuComponentThemes>,
    feedback: Rc<FeedbackComponentThemes>,
}

impl SharedDefaults {
    fn new() -> Self {
        let popup_elevation = ControlTheme::default().elevation.popup;
        let mut surfaces = SurfaceComponentThemes::default();
        surfaces.card_theme.elevation = Some(popup_elevation.min(1.0));
        Self {
            typography: Rc::default(),
            icons_and_input: Rc::default(),
            buttons: Rc::default(),
            navigation: Rc::default(),
            selection_controls: Rc::default(),
            surfaces: Rc::new(surfaces),
            content: Rc::default(),
            menus: Rc::default(),
            feedback: Rc::default(),
        }
    }
}

thread_local! {
    static SHARED_DEFAULTS: SharedDefaults = SharedDefaults::new();
}

/// The theme in `slot`, built again when a test or DevTools has switched the
/// platform since.
fn shared_default(slot: &mut Option<Rc<ThemeData>>, scheme: fn() -> ColorScheme) -> Rc<ThemeData> {
    slot.take_if(|theme| theme.core().platform != TargetPlatform::current());
    slot.get_or_insert_with(|| ThemeData::from_color_scheme_shared(scheme()))
        .clone()
}

fn defaults_from_color_scheme(color_scheme: ColorScheme) -> ThemeDataInner {
    SHARED_DEFAULTS.with(|shared| {
        let core = default_core_theme(color_scheme, shared.typography.clone());
        let colors = default_legacy_colors(color_scheme);
        let control_theme = Rc::new(build_control_theme(&core, &colors));
        ThemeDataInner {
            core,
            colors,
            control_theme,
            extensions: Rc::default(),
            icons_and_input: shared.icons_and_input.clone(),
            buttons: shared.buttons.clone(),
            navigation: shared.navigation.clone(),
            selection_controls: shared.selection_controls.clone(),
            surfaces: shared.surfaces.clone(),
            content: shared.content.clone(),
            menus: shared.menus.clone(),
            feedback: shared.feedback.clone(),
        }
    })
}

fn default_core_theme(color_scheme: ColorScheme, typography: Rc<Typography>) -> Rc<CoreThemeData> {
    let brightness = color_scheme.brightness;
    let text_theme = match brightness {
        Brightness::Light => TextTheme::light(),
        Brightness::Dark => TextTheme::dark(),
    };
    Rc::new(CoreThemeData {
        brightness,
        color_scheme,
        primary_text_theme: text_theme.clone(),
        text_theme,
        typography,
        use_material3: true,
        visual_density: VisualDensity::default(),
        material_tap_target_size: MaterialTapTargetSize::default(),
        platform: TargetPlatform::default(),
        page_transitions_theme: PageTransitionsTheme::default(),
        splash_factory: SplashFactory::Ripple,
        apply_elevation_overlay_color: brightness == Brightness::Dark,
    })
}

fn default_legacy_colors(color_scheme: ColorScheme) -> Rc<LegacyThemeColors> {
    // The ink of Flutter's `ThemeData()` is neutral, not of the scheme.
    let (ink, highlight, splash) = match color_scheme.brightness {
        Brightness::Dark => (
            Color::WHITE,
            Color::rgba(204, 204, 204, 0x40),
            Color::rgba(204, 204, 204, 0x40),
        ),
        Brightness::Light => (
            Color::BLACK,
            Color::rgba(188, 188, 188, 0x66),
            Color::rgba(200, 200, 200, 0x66),
        ),
    };
    Rc::new(LegacyThemeColors {
        canvas_color: color_scheme.surface,
        card_color: color_scheme.surface_container_low,
        disabled_color: alpha(color_scheme.on_surface, 0.38),
        divider_color: color_scheme.outline_variant,
        focus_color: alpha(ink, 0.12),
        highlight_color: highlight,
        hint_color: color_scheme.on_surface_variant,
        hover_color: alpha(ink, 0.04),
        primary_color: color_scheme.primary,
        primary_color_dark: color_scheme.primary_container,
        primary_color_light: color_scheme.primary_fixed,
        scaffold_background_color: color_scheme.surface,
        secondary_header_color: color_scheme.secondary_container,
        shadow_color: color_scheme.shadow,
        splash_color: splash,
        unselected_widget_color: color_scheme.on_surface_variant,
        dialog_background_color: color_scheme.surface_container_high,
        indicator_color: color_scheme.primary,
    })
}

fn set_if_some<T>(slot: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *slot = value;
    }
}

impl Default for ThemeData {
    fn default() -> Self {
        Self::light()
    }
}

/// Inherited Material theme scope.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Theme {
    #[builder(setter(into))]
    pub data: ThemeData,
    #[builder(setter(into))]
    pub child: Widget,
}

impl Theme {
    #[must_use]
    pub fn new(data: ThemeData, child: impl Into<Widget>) -> Self {
        Self {
            data,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Option<ThemeData> {
        Self::of_shared(context)
            .map(|theme| (*theme).clone())
            .or_else(|| context.depend_on::<ThemeData>())
    }

    /// Reads the ambient theme without copying the large theme descriptor onto
    /// the native UI stack. Material application roots use this shared form.
    #[must_use]
    pub(crate) fn of_shared(context: &BuildContext<'_>) -> Option<Rc<ThemeData>> {
        context
            .depend_on_shared::<ThemeData>()
            .or_else(|| context.depend_on::<Rc<ThemeData>>())
    }

    /// Reads the ambient Material theme without subscribing to the whole-theme
    /// identity. Family adapters pair this with exact shared group dependencies.
    #[must_use]
    pub(crate) fn find_shared(context: &BuildContext<'_>) -> Option<Rc<ThemeData>> {
        context
            .find_shared::<ThemeData>()
            .or_else(|| context.find::<Rc<ThemeData>>())
    }

    /// Installs one shared theme descriptor plus the derived control scopes.
    pub(crate) fn scope_shared(data: Rc<ThemeData>, child: Widget) -> Widget {
        use incular_widgets::internal::shared_environment_scope;

        let controls = data.control_theme_shared();
        let core = data.core_shared();
        let colors = data.colors_shared();
        let icons_and_input = data.icons_and_input_shared();
        let buttons = data.buttons_shared();
        let navigation = data.navigation_shared();
        let selection = data.selection_controls_shared();
        let surfaces = data.surfaces_shared();
        let content = data.content_shared();
        let menus = data.menus_shared();
        let feedback = data.feedback_shared();
        let child = shared_environment_scope(controls, child);
        let child = shared_environment_scope(feedback, child);
        let child = shared_environment_scope(menus, child);
        let child = shared_environment_scope(content, child);
        let child = shared_environment_scope(surfaces, child);
        let child = shared_environment_scope(selection, child);
        let child = shared_environment_scope(navigation, child);
        let child = shared_environment_scope(buttons, child);
        let child = shared_environment_scope(icons_and_input, child);
        let child = shared_environment_scope(colors, child);
        let child = shared_environment_scope(core, child);
        shared_environment_scope(data, child)
    }
}

impl From<Theme> for Widget {
    fn from(value: Theme) -> Self {
        Theme::scope_shared(Rc::new(value.data), value.child)
    }
}

/// Data-only animated theme descriptor. The runtime can interpolate the
/// supplied endpoints without forcing components to own animation state.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct AnimatedTheme {
    #[builder(setter(into))]
    pub data: ThemeData,
    pub duration: Duration,
    #[builder(setter(into))]
    pub child: Widget,
}

impl AnimatedTheme {
    #[must_use]
    pub fn new(data: ThemeData, duration: Duration, child: impl Into<Widget>) -> Self {
        Self {
            data,
            duration,
            child: child.into(),
        }
    }
}

#[derive(Clone)]
struct AnimatedThemeTransitionState {
    start: RefCell<Option<ThemeData>>,
    target: ThemeData,
    controller: AnimationController,
}

impl AnimatedThemeTransitionState {
    fn displayed(&self, fallback: &ThemeData) -> ThemeData {
        let start = self
            .start
            .borrow()
            .clone()
            .unwrap_or_else(|| fallback.clone());
        start.lerp(&self.target, self.controller.value())
    }
}

impl From<AnimatedTheme> for Widget {
    fn from(value: AnimatedTheme) -> Self {
        if value.duration.is_zero() {
            return Theme::new(value.data, value.child).into();
        }

        let controller = AnimationController::new(value.duration);
        let ticker = controller.clone();
        let revision = Rc::new(std::cell::Cell::new(0_u64));
        let transition = Rc::new(AnimatedThemeTransitionState {
            start: RefCell::new(None),
            target: value.data,
            controller: controller.clone(),
        });
        let transition_for_build = transition.clone();
        let child = value.child;
        let animated = Widget::stateful_builder(revision.clone(), move |context| {
            let ambient = Theme::of_shared(context).unwrap_or_else(ThemeData::light_shared);
            if transition_for_build.start.borrow().is_none() {
                transition_for_build.start.replace(Some((*ambient).clone()));
            }
            let displayed = transition_for_build.displayed(&ambient);
            Theme::new(displayed, child.clone()).into()
        });
        let replacement = transition.clone();
        let bridge = AnimationRetargetBridge::new(transition, move |previous| {
            if previous.target == replacement.target {
                replacement.start.replace(previous.start.borrow().clone());
                replacement
                    .controller
                    .adopt_timeline_from(&previous.controller);
            } else {
                let fallback = previous.target.clone();
                let displayed = previous.displayed(&fallback);
                replacement.start.replace(Some(displayed));
                replacement.controller.reset();
            }
        });
        Widget::animation_ticker_with_retarget(ticker, true, revision, Some(bridge), animated)
    }
}

/// Theme data for the legacy `ButtonTheme` API.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
#[builder(field_defaults(default, setter(strip_option, into)))]
pub struct ButtonThemeData {
    pub style: Option<ButtonStyle>,
    pub height: Option<f32>,
    pub min_width: Option<f32>,
    pub shape: Option<BorderRadius>,
}

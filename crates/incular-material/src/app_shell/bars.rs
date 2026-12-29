use super::vocabulary::K_TOOLBAR_HEIGHT;
use crate::material_theme::{
    ComponentThemeData, NavigationComponentThemes, Theme, ThemeData, helpers::finite_non_negative,
};
use crate::surfaces::Material;
use incular_config::{
    Alignment, Brightness, Constraints, CrossAxisAlignment, EdgeInsets, MainAxisSize,
};
use incular_controls::{ControlTheme, current_control_theme};
use incular_core::{Color, Offset, Size};
use incular_text::TextStyle;
use incular_widgets::internal::{Expanded, Flexible, text_and_icon_theme};
use incular_widgets::{
    Align, AnnotatedRegion, BorderRadius, Column, Container, CustomMultiChildLayout,
    DefaultTextStyle, IconThemeData, LayoutId, MultiChildLayoutContext, MultiChildLayoutDelegate,
    Padding, Positioned, Row, SizedBox, Stack, SystemUiOverlayStyle, Text, TextDirection, Widget,
};
use typed_builder::TypedBuilder;

/// A Material top app bar composed from a title, optional leading control, and
/// trailing action widgets.
#[derive(Clone, TypedBuilder)]
pub struct AppBar {
    #[builder(setter(into))]
    title: Widget,
    #[builder(default, setter(strip_option, into))]
    leading: Option<Widget>,
    #[builder(
        default = Vec::new(),
        setter(transform = |actions: impl IntoIterator<Item = impl Into<Widget>>| {
            actions.into_iter().map(Into::into).collect::<Vec<Widget>>()
        })
    )]
    actions: Vec<Widget>,
    #[builder(default, setter(strip_option, into))]
    bottom: Option<Widget>,
    #[builder(default, setter(strip_option))]
    background: Option<Color>,
    #[builder(default, setter(strip_option))]
    foreground: Option<Color>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    elevation: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value).max(1.0))))]
    toolbar_height: Option<f32>,
    #[builder(default = true)]
    automatically_imply_leading: bool,
    #[builder(default, setter(transform = |value: bool| Some(value)))]
    center_title: Option<bool>,
    #[builder(default, setter(transform = |value: f32| Some(value.max(0.0))))]
    title_spacing: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(value.max(0.0))))]
    leading_width: Option<f32>,
    #[builder(default, setter(strip_option, into))]
    flexible_space: Option<Widget>,
    #[builder(default, setter(strip_option))]
    shadow_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    surface_tint_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    shape: Option<BorderRadius>,
    /// Whether the bar pads its toolbar by the top safe inset (Flutter's
    /// `AppBar.primary`); the background still covers the status bar.
    #[builder(default = true)]
    primary: bool,
    #[builder(default, setter(strip_option))]
    system_overlay_style: Option<SystemUiOverlayStyle>,
}

impl AppBar {
    #[must_use]
    pub fn new(title: impl Into<Widget>) -> Self {
        Self {
            title: title.into(),
            leading: None,
            actions: Vec::new(),
            bottom: None,
            background: None,
            foreground: None,
            elevation: None,
            toolbar_height: None,
            automatically_imply_leading: true,
            center_title: None,
            title_spacing: None,
            leading_width: None,
            flexible_space: None,
            shadow_color: None,
            surface_tint_color: None,
            shape: None,
            system_overlay_style: None,
            primary: true,
        }
    }

    #[must_use]
    pub fn leading(mut self, child: impl Into<Widget>) -> Self {
        self.leading = Some(child.into());
        self
    }

    #[must_use]
    pub fn actions(mut self, actions: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        self.actions = actions.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn action(mut self, action: impl Into<Widget>) -> Self {
        self.actions.push(action.into());
        self
    }

    #[must_use]
    pub fn bottom(mut self, bottom: impl Into<Widget>) -> Self {
        self.bottom = Some(bottom.into());
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    #[must_use]
    pub fn foreground_color(mut self, color: Color) -> Self {
        self.foreground = Some(color);
        self
    }

    /// Flutter's `AppBar.systemOverlayStyle`: replaces the status-bar style
    /// the bar would otherwise derive from its background.
    #[must_use]
    pub fn system_overlay_style(mut self, style: SystemUiOverlayStyle) -> Self {
        self.system_overlay_style = Some(style);
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = Some(finite_non_negative(elevation));
        self
    }

    /// Whether the toolbar is padded by the top safe inset (Flutter's
    /// `AppBar.primary`, default `true`).
    #[must_use]
    pub fn primary(mut self, value: bool) -> Self {
        self.primary = value;
        self
    }

    #[must_use]
    pub fn toolbar_height(mut self, height: f32) -> Self {
        self.toolbar_height = Some(finite_non_negative(height).max(1.0));
        self
    }

    #[must_use]
    pub fn automatically_imply_leading(mut self, value: bool) -> Self {
        self.automatically_imply_leading = value;
        self
    }

    /// Centers the title in the remaining width between the leading slot
    /// and the actions instead of aligning it to the leading edge. The
    /// title gap is kept as the minimum on each side; wider content is
    /// constrained to the remaining width and stays centered, while side
    /// slots keep their reserved sizes and positions.
    #[must_use]
    pub fn center_title(mut self, value: bool) -> Self {
        self.center_title = Some(value);
        self
    }

    /// Gap between the leading control (or leading edge) and the title.
    /// In the default start-aligned toolbar this gap is exact; with
    /// `center_title` it is the minimum gap kept on each side of the
    /// centered title.
    #[must_use]
    pub fn title_spacing(mut self, value: f32) -> Self {
        self.title_spacing = Some(value.max(0.0));
        self
    }

    /// Width of the leading slot. Applies around explicit leading content
    /// as well as the implied placeholder: content fills the slot, and the
    /// title starts one slot plus the title gap later. Unset means the
    /// natural content width (or zero with no leading).
    #[must_use]
    pub fn leading_width(mut self, value: f32) -> Self {
        self.leading_width = Some(value.max(0.0));
        self
    }

    #[must_use]
    pub fn flexible_space(mut self, value: impl Into<Widget>) -> Self {
        self.flexible_space = Some(value.into());
        self
    }

    #[must_use]
    pub fn shadow_color(mut self, value: Color) -> Self {
        self.shadow_color = Some(value);
        self
    }

    #[must_use]
    pub fn surface_tint_color(mut self, value: Color) -> Self {
        self.surface_tint_color = Some(value);
        self
    }

    #[must_use]
    pub fn shape(mut self, value: BorderRadius) -> Self {
        self.shape = Some(value);
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        // Without a context the default `ThemeData` applies, which is Material 3.
        self.build_with_theme(
            theme,
            None,
            incular_config::TargetPlatform::default(),
            true,
            None,
            0.0,
        )
    }

    /// The bar's resolved background: its own, then the inherited app bar
    /// theme's, then the surface color.
    fn resolved_background(
        &self,
        theme: &ControlTheme,
        inherited: Option<&ComponentThemeData>,
    ) -> Color {
        self.background
            .or_else(|| inherited.and_then(|data| data.background_color.or(data.color)))
            .unwrap_or(theme.colors.surface)
    }

    fn build_with_theme(
        &self,
        theme: &ControlTheme,
        inherited: Option<&ComponentThemeData>,
        platform: incular_config::TargetPlatform,
        use_material3: bool,
        toolbar_height_override: Option<f32>,
        top_inset: f32,
    ) -> Widget {
        let background = self.resolved_background(theme, inherited);
        let inherited = inherited.cloned().unwrap_or_default();
        // Flutter's `AppBar` order: the widget's style, then the theme's, then
        // one derived from the background's estimated brightness. Material 3
        // makes the status bar transparent so it shows the bar's own colour.
        let overlay_style = self
            .system_overlay_style
            .or(inherited.system_overlay_style)
            .unwrap_or_else(|| {
                overlay_style_for_brightness(
                    ThemeData::estimate_brightness_for_color(background),
                    use_material3.then_some(Color::TRANSPARENT),
                )
            });
        let foreground = self
            .foreground
            .or(inherited.foreground_color)
            .unwrap_or(theme.colors.foreground);
        let spacing = self
            .title_spacing
            .or(inherited.title_spacing)
            .unwrap_or(16.0);
        let leading_width = self.leading_width.or(inherited.leading_width);
        // Flutter's `_getEffectiveCenterTitle`: centered on iOS and macOS
        // with fewer than two actions.
        let center_title = self
            .center_title
            .or(inherited.center_title)
            .unwrap_or_else(|| platform.is_apple() && self.actions.len() < 2);
        // AppBar's `toolbarHeight ?? kToolbarHeight`.
        let toolbar_height = toolbar_height_override
            .or(self.toolbar_height)
            .or(inherited.toolbar_height)
            .unwrap_or(K_TOOLBAR_HEIGHT)
            .max(1.0);
        // Shared slot geometry for both alignments, composed from neutral
        // primitives. The Row measures fixed slots first — the leading slot
        // at exactly `leading_width` when configured (around explicit
        // content as well as the implied placeholder), then each action at
        // its natural size — and the title cell takes whatever width
        // remains via one `Expanded`. The title is therefore constrained
        // to the remaining width instead of pushing fitting actions out,
        // and fixed slots are never shrunk or dropped: when the toolbar is
        // too narrow the excess extends past the trailing edge.
        // Distributing alignment would absorb the title gap into free
        // space, so the row stays start-aligned and the title cell carries
        // its own alignment: leading edge with the exact gap, or centered
        // in the remaining width with the gap kept as the minimum on each
        // side.
        // Material 3's leading: tightly `leadingWidth ?? _kLeadingWidth`
        // wide, and `NavigationToolbar` gives it the toolbar's full height.
        let leading_slot: Option<Widget> = match self.leading.clone() {
            Some(leading) => Some(
                SizedBox::new()
                    .width(leading_width.unwrap_or(K_TOOLBAR_HEIGHT))
                    .height(toolbar_height)
                    .child(leading)
                    .into(),
            ),
            None if self.automatically_imply_leading => {
                Some(SizedBox::new().width(leading_width.unwrap_or(0.0)).into())
            }
            None => None,
        };
        // `NavigationToolbar` keeps `middleSpacing` on both sides of the
        // title: it starts that far after the leading slot and its width
        // leaves twice the spacing.
        let title_content: Widget = Padding::symmetric(spacing, 0.0, self.title.clone()).into();
        let title_alignment = if center_title {
            Alignment::CENTER
        } else {
            Alignment::CENTER_LEFT
        };
        let mut row_children = Vec::with_capacity(2 + self.actions.len());
        row_children.extend(leading_slot);
        row_children.push(Expanded::new(Align::new(title_alignment, title_content)).into());
        row_children.extend(self.actions.iter().cloned());
        let row: Widget = Row::new(row_children)
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .into();
        let toolbar_child: Widget = if let Some(flexible) = self.flexible_space.clone() {
            // Flexible space is a background layer. Keeping the toolbar row
            // above it prevents the common accidental child replacement that
            // used to make titles/actions disappear when this slot was set.
            Stack::aligned(Alignment::TOP_LEFT, [flexible, row]).into()
        } else {
            row
        };
        let toolbar = Container::new()
            .height(toolbar_height)
            // Flutter's toolbar is unpadded and `actionsPadding` is zero.
            .padding(inherited.padding.unwrap_or(EdgeInsets::ZERO))
            .color(background)
            .child(toolbar_child);
        // Carry AppBar foreground policy through the normal inherited text and
        // icon environments so title/action descendants resolve the same
        // color without each action being rebuilt or recolored individually.
        let toolbar = text_and_icon_theme(
            DefaultTextStyle::new(TextStyle::default().color(foreground), toolbar),
            IconThemeData::new().color(foreground),
        );
        // Flutter's `AppBar` puts the toolbar and its `bottom` in one
        // `Material`: the bar's background, elevation and hit surface cover
        // the bottom slot too.
        let content = if let Some(bottom) = self.bottom.clone() {
            Column::new([toolbar, bottom])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into()
        } else {
            toolbar
        };
        // Flutter's `AppBar` wraps the toolbar and its `bottom` in
        // `SafeArea(bottom: false)`; the Material below still paints the
        // inset, so the status bar shows the bar's own colour.
        let content: Widget = if top_inset > 0.0 {
            Padding::new(EdgeInsets::only(0.0, top_inset, 0.0, 0.0), content).into()
        } else {
            content
        };
        let material: Widget = Material::new(content)
            .color(background)
            .shadow_color(
                self.shadow_color
                    .or(inherited.shadow_color)
                    .unwrap_or(Color::rgba(0, 0, 0, 80)),
            )
            .surface_tint_color(
                self.surface_tint_color
                    .or(inherited.surface_tint_color)
                    .unwrap_or(Color::TRANSPARENT),
            )
            .elevation(self.elevation.or(inherited.elevation).unwrap_or(0.0))
            .border_radius(self.shape.or(inherited.shape).unwrap_or(BorderRadius::ZERO))
            .into();
        AnnotatedRegion::new(overlay_style, material).into()
    }
}

impl From<AppBar> for Widget {
    fn from(value: AppBar) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let navigation = context.depend_on_shared::<NavigationComponentThemes>();
            let theme_data = Theme::of_shared(context);
            let platform = theme_data
                .as_ref()
                .map(|theme| theme.core().platform)
                .unwrap_or_default();
            let use_material3 = theme_data
                .as_ref()
                .is_none_or(|theme| theme.core().use_material3);
            value.build_with_theme(
                &current_control_theme(context),
                navigation.as_ref().map(|themes| &themes.app_bar_theme),
                platform,
                use_material3,
                None,
                if value.primary {
                    context.safe_insets().top
                } else {
                    0.0
                },
            )
        }))
    }
}

/// Material app bar for a [`incular_widgets::CustomScrollView`]. Pass this
/// descriptor as a [`incular_widgets::Sliver`] to enable retained pinning,
/// floating, snapping or stretching. A pinned fixed-height toolbar remains
/// visible even when floating is also enabled.
/// Conversion to an ordinary [`Widget`] supplies only the static box
/// presentation; stretching applies only to the retained sliver because it
/// consumes the viewport's leading overscroll.
/// Explicit expanded/collapsed heights select retained resizing and describe
/// the entire header, including its bottom slot. The collapsed default is the
/// configured toolbar height; the expanded default is the collapsed height.
/// Without explicit heights, the header measures its natural content and
/// stretches that measurement.
/// Snapping animates a partially revealed floating header to the revealed or
/// hidden edge when scrolling ends. Snap implies floating presentation: with
/// `floating` unset, a snapped header still floats (`Scroll` upgrades to
/// `Floating`, `Pinned` upgrades to `FloatingPinned`) so the option always
/// has observable behavior. Snap animates the collapsible range; a fixed
/// natural height with no collapse range keeps floating presentation but
/// stays put. The animation drives presentation only; the logical scroll
/// extent never moves for it.
#[derive(Clone, TypedBuilder)]
pub struct SliverAppBar {
    #[builder(default = AppBar::new(Text::new("")))]
    app_bar: AppBar,
    #[builder(default)]
    pinned: bool,
    #[builder(default)]
    floating: bool,
    #[builder(default)]
    snap: bool,
    #[builder(default)]
    stretch: bool,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    expanded_height: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    collapsed_height: Option<f32>,
}

impl SliverAppBar {
    #[must_use]
    pub fn new() -> Self {
        Self {
            app_bar: AppBar::new(Text::new("")),
            pinned: false,
            floating: false,
            snap: false,
            stretch: false,
            expanded_height: None,
            collapsed_height: None,
        }
    }

    #[must_use]
    pub fn from_app_bar(app_bar: AppBar) -> Self {
        Self {
            app_bar,
            ..Self::new()
        }
    }

    #[must_use]
    pub fn title(mut self, title: impl Into<Widget>) -> Self {
        self.app_bar.title = title.into();
        self
    }

    #[must_use]
    pub fn app_bar(mut self, app_bar: AppBar) -> Self {
        self.app_bar = app_bar;
        self
    }

    #[must_use]
    pub fn pinned(mut self, value: bool) -> Self {
        self.pinned = value;
        self
    }

    #[must_use]
    pub fn floating(mut self, value: bool) -> Self {
        self.floating = value;
        self
    }

    /// Enables snap-to-edge when scrolling ends with the header partially
    /// revealed. Snap implies floating presentation: without [`Self::floating`]
    /// the header still floats (`Scroll` upgrades to `Floating`, `Pinned`
    /// upgrades to `FloatingPinned`). Snap animates the collapsible range, so
    /// a fixed natural height with no collapse range keeps its floating
    /// presentation but has no edge to animate to. A new scroll activity
    /// interrupts the animation from its current presentation even before the
    /// offset moves, and an end stranded inside that newer activity never
    /// starts a run; leading overscroll keeps stretch ownership while it
    /// lasts. Under reduced motion the endpoint resolves immediately without
    /// animating.
    #[must_use]
    pub fn snap(mut self, value: bool) -> Self {
        self.snap = value;
        self
    }

    #[must_use]
    pub fn stretch(mut self, value: bool) -> Self {
        self.stretch = value;
        self
    }

    #[must_use]
    pub fn expanded_height(mut self, value: f32) -> Self {
        self.expanded_height = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn collapsed_height(mut self, value: f32) -> Self {
        self.collapsed_height = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        let height = self
            .collapsed_height
            .or(self.expanded_height)
            .unwrap_or(self.app_bar.toolbar_height.unwrap_or(K_TOOLBAR_HEIGHT));
        let app_bar = self.app_bar.clone().toolbar_height(height);
        app_bar.build(theme)
    }
}

impl incular_widgets::Sliver for SliverAppBar {
    fn build(&self, controller: &incular_scroll::ScrollController) -> Widget {
        incular_widgets::Sliver::build_with_config(
            self,
            controller,
            incular_config::Axis::Vertical,
            false,
        )
    }

    fn build_with_config(
        &self,
        controller: &incular_scroll::ScrollController,
        axis: incular_config::Axis,
        reverse: bool,
    ) -> Widget {
        self.retained_header()
            .build_with_config(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        controller: &incular_scroll::ScrollController,
        axis: incular_config::Axis,
        reverse: bool,
    ) -> Box<dyn incular_widgets::internal::RenderSliver> {
        self.retained_header()
            .create_render_sliver(controller, axis, reverse)
    }
}

impl SliverAppBar {
    fn retained_header(&self) -> Box<dyn incular_widgets::Sliver> {
        // Keep theme lookup in the mounted subtree. The neutral header owns
        // scroll geometry and the snap presentation animation; Material maps
        // its configuration into neutral behavior and supplies only deferred
        // presentation. Snap implies floating so the option always has
        // observable behavior.
        let floating = self.floating || self.snap;
        if self.expanded_height.is_some() || self.collapsed_height.is_some() {
            use incular_widgets::{
                SliverHeaderOverscrollBehavior, SliverHeaderScrollBehavior, SliverResizingHeader,
            };

            let min = self
                .collapsed_height
                .unwrap_or(self.app_bar.toolbar_height.unwrap_or(K_TOOLBAR_HEIGHT));
            let max = self.expanded_height.unwrap_or(min).max(min);
            let behavior = match (self.pinned, floating) {
                (false, false) => SliverHeaderScrollBehavior::Scroll,
                (true, false) => SliverHeaderScrollBehavior::Pinned,
                (false, true) => SliverHeaderScrollBehavior::Floating,
                (true, true) => SliverHeaderScrollBehavior::FloatingPinned,
            };
            let overscroll = if self.stretch {
                SliverHeaderOverscrollBehavior::Stretch
            } else {
                SliverHeaderOverscrollBehavior::Translate
            };
            return Box::new(
                SliverResizingHeader::new(min, max, self.resizing_child())
                    .scroll_behavior(behavior)
                    .overscroll_behavior(overscroll)
                    .snap(self.snap),
            );
        }
        if self.stretch {
            use incular_widgets::{SliverHeaderScrollBehavior, SliverNaturalHeader};

            let behavior = match (self.pinned, floating) {
                (false, false) => SliverHeaderScrollBehavior::Scroll,
                (true, false) => SliverHeaderScrollBehavior::Pinned,
                (false, true) => SliverHeaderScrollBehavior::Floating,
                (true, true) => SliverHeaderScrollBehavior::FloatingPinned,
            };
            // The same Flex structure measures naturally while unbounded and
            // fills the toolbar while tight, so no height is guessed and slot
            // identity survives measurement and stretch alike.
            return Box::new(
                SliverNaturalHeader::new(self.resizing_child())
                    .scroll_behavior(behavior)
                    .overscroll_behavior(incular_widgets::SliverHeaderOverscrollBehavior::Stretch)
                    .snap(self.snap),
            );
        }
        if self.pinned && !self.snap {
            // Fixed-height pinning keeps precedence when floating is also
            // enabled; only an explicit snap upgrades past it.
            Box::new(incular_widgets::PinnedHeaderSliver::new(Widget::from(
                self.clone(),
            )))
        } else if floating {
            if self.pinned {
                // Snap-implied FloatingPinned without explicit heights or
                // stretch: measure naturally so the upgrade has content to
                // present. A fixed natural height has no collapse range, so
                // snap stays inert there by construction (documented on
                // [`Self::snap`]); the floating presentation itself applies.
                Box::new(
                    incular_widgets::SliverNaturalHeader::new(self.resizing_child())
                        .scroll_behavior(
                            incular_widgets::SliverHeaderScrollBehavior::FloatingPinned,
                        )
                        .snap(self.snap),
                )
            } else {
                Box::new(
                    incular_widgets::SliverFloatingHeader::new(Widget::from(self.clone()))
                        .snap(self.snap),
                )
            }
        } else {
            Box::new(incular_widgets::SliverToBoxAdapter::new(Widget::from(
                self.clone(),
            )))
        }
    }

    fn resizing_child(&self) -> Widget {
        let mut app_bar = self.app_bar.clone();
        let bottom = app_bar.bottom.take();
        let natural_toolbar = app_bar.toolbar_height.unwrap_or(K_TOOLBAR_HEIGHT);
        // Flex measures the bottom first under real cross constraints, then
        // gives the toolbar the remainder when bounded. While unbounded the
        // flex children degrade to natural measurement, so resolve the
        // configured toolbar height instead of collapsing to zero. Both cases
        // keep the same slot structure.
        let toolbar = Widget::from(incular_widgets::LayoutBuilder::new(
            move |context, constraints| {
                let height = if constraints.max_height().is_finite() {
                    constraints.max_height()
                } else {
                    natural_toolbar
                };
                // The toolbar inherits the app bar theme like the bottom slot
                // and the plain bar do, so its background and overlay agree.
                let navigation = context.depend_on_shared::<NavigationComponentThemes>();
                let theme_data = Theme::of_shared(context);
                let platform = theme_data
                    .as_ref()
                    .map(|theme| theme.core().platform)
                    .unwrap_or_default();
                let use_material3 = theme_data
                    .as_ref()
                    .is_none_or(|theme| theme.core().use_material3);
                app_bar.build_with_theme(
                    &current_control_theme(context),
                    navigation.as_ref().map(|themes| &themes.app_bar_theme),
                    platform,
                    use_material3,
                    // What the `toolbar_height` setter would store.
                    Some(finite_non_negative(height).max(1.0)),
                    0.0,
                )
            },
        ));
        let child = if let Some(bottom) = bottom {
            // A loose flexible child of a min-size column is legal while the
            // column is unbounded (Flutter `RenderFlex` rejects only a max
            // size or a tight fit), so the natural measurement lays the
            // toolbar out at its configured height. When bounded, the toolbar
            // fills the loose remainder, so the column still spans the bar.
            let column: Widget = Column::new([Flexible::new(toolbar).into(), bottom])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into();
            // The bar's background spans the bottom slot, as the single
            // `Material` of Flutter's `AppBar` does.
            let bar = self.app_bar.clone();
            incular_widgets::Builder::new(move |context| {
                let navigation = context.depend_on_shared::<NavigationComponentThemes>();
                let color = bar.resolved_background(
                    &current_control_theme(context),
                    navigation.as_ref().map(|themes| &themes.app_bar_theme),
                );
                incular_widgets::ColoredBox::new(color, column.clone()).into()
            })
            .into()
        } else {
            toolbar
        };
        incular_widgets::ClipRect::new(child).into()
    }
}

impl Default for SliverAppBar {
    fn default() -> Self {
        Self::new()
    }
}

impl From<SliverAppBar> for Widget {
    fn from(value: SliverAppBar) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(&current_control_theme(context))
        }))
    }
}

/// A retained page scaffold with app bar, body, bottom navigation, and FAB
/// slots.  Navigation/routing remains owned by `incular-navigation`.
#[derive(Clone, TypedBuilder)]
pub struct Scaffold {
    #[builder(setter(into))]
    body: Widget,
    #[builder(default, setter(strip_option))]
    app_bar: Option<AppBar>,
    #[builder(default, setter(strip_option, into))]
    bottom_navigation_bar: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    floating_action_button: Option<Widget>,
    #[builder(default, setter(strip_option))]
    background: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    drawer: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    end_drawer: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    bottom_app_bar: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    bottom_sheet: Option<Widget>,
    #[builder(default = true)]
    resize_to_avoid_bottom_inset: bool,
    #[builder(default)]
    extend_body: bool,
    #[builder(default = true)]
    primary: bool,
    #[builder(default)]
    extend_body_behind_app_bar: bool,
}

impl Scaffold {
    #[must_use]
    pub fn new(body: impl Into<Widget>) -> Self {
        Self {
            body: body.into(),
            app_bar: None,
            bottom_navigation_bar: None,
            floating_action_button: None,
            background: None,
            drawer: None,
            end_drawer: None,
            bottom_app_bar: None,
            bottom_sheet: None,
            resize_to_avoid_bottom_inset: true,
            extend_body: false,
            extend_body_behind_app_bar: false,
            primary: true,
        }
    }

    #[must_use]
    pub fn app_bar(mut self, app_bar: AppBar) -> Self {
        self.app_bar = Some(app_bar);
        self
    }

    #[must_use]
    pub fn bottom_navigation_bar(mut self, bar: impl Into<Widget>) -> Self {
        self.bottom_navigation_bar = Some(bar.into());
        self
    }

    #[must_use]
    pub fn floating_action_button(mut self, button: impl Into<Widget>) -> Self {
        self.floating_action_button = Some(button.into());
        self
    }

    #[must_use]
    pub fn drawer(mut self, drawer: impl Into<Widget>) -> Self {
        self.drawer = Some(drawer.into());
        self
    }

    #[must_use]
    pub fn end_drawer(mut self, drawer: impl Into<Widget>) -> Self {
        self.end_drawer = Some(drawer.into());
        self
    }

    /// Bottom bar shown when no bottom navigation bar is set. When both are
    /// set, `bottom_navigation_bar` takes the bottom region and the bottom
    /// app bar is not shown.
    #[must_use]
    pub fn bottom_app_bar(mut self, bar: impl Into<Widget>) -> Self {
        self.bottom_app_bar = Some(bar.into());
        self
    }

    #[must_use]
    pub fn bottom_sheet(mut self, sheet: impl Into<Widget>) -> Self {
        self.bottom_sheet = Some(sheet.into());
        self
    }

    /// Excludes the bottom view inset from this scaffold's usable layout area.
    /// All slots, including floating controls and bottom bars, reflow above it.
    /// Disable this on a nested scaffold when its parent already avoids the inset.
    #[must_use]
    pub fn resize_to_avoid_bottom_inset(mut self, value: bool) -> Self {
        self.resize_to_avoid_bottom_inset = value;
        self
    }

    /// Extends the body beneath the bottom region (sheet and bottom bar).
    /// That region stays bottom-aligned and paints above the body.
    #[must_use]
    pub fn extend_body(mut self, value: bool) -> Self {
        self.extend_body = value;
        self
    }

    /// Extends the body beneath the app bar, including its bottom content.
    /// Whether the app bar is the primary content at the top of the screen, so it
    /// takes the top safe inset (Flutter's `Scaffold.primary`, default `true`).
    #[must_use]
    pub fn primary(mut self, value: bool) -> Self {
        self.primary = value;
        self
    }

    #[must_use]
    pub fn extend_body_behind_app_bar(mut self, value: bool) -> Self {
        self.extend_body_behind_app_bar = value;
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    #[must_use]
    pub fn build(
        &self,
        context: &incular_widgets::BuildContext<'_>,
        theme: &ControlTheme,
    ) -> Widget {
        let scaffold_background = context
            .depend_on_shared::<crate::material_theme::LegacyThemeColors>()
            .map_or(theme.colors.background, |colors| {
                colors.scaffold_background_color
            });
        let has_bottom_bar = self.bottom_navigation_bar.is_some() || self.bottom_app_bar.is_some();
        // Flutter's `_addIfNonNull` flags: the body drops the inset that the
        // app bar or bottom bar pads itself, and keeps the rest.
        let body = incular_widgets::RemovePadding::new(
            Material::new(self.body.clone()).color(self.background.unwrap_or(scaffold_background)),
        )
        .top(self.app_bar.is_some())
        .bottom(has_bottom_bar);
        let mut children: Vec<Widget> = vec![LayoutId::new("body", Widget::from(body)).into()];

        if let Some(app_bar) = &self.app_bar {
            // `ScaffoldState`: the app bar takes the top inset only when it is
            // `primary`; otherwise its own padding is removed.
            let bar = incular_widgets::RemovePadding::new(
                Widget::from(app_bar.clone()).with_key("scaffold-app-bar"),
            )
            .top(!self.primary);
            children.push(LayoutId::new("app-bar", bar).into());
        }

        let mut bottom_children = Vec::new();
        if let Some(sheet) = self.bottom_sheet.clone() {
            bottom_children.push(sheet);
        }
        if let Some(bottom) = self
            .bottom_navigation_bar
            .clone()
            .or_else(|| self.bottom_app_bar.clone())
        {
            bottom_children.push(bottom);
        }
        if !bottom_children.is_empty() {
            let region: Widget = Column::new(bottom_children)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into();
            // Bars pad their own bottom inset, so only the top is removed.
            let region =
                incular_widgets::RemovePadding::new(region.with_key("scaffold-bottom-region"))
                    .top(true);
            children.push(LayoutId::new("bottom-region", region).into());
        }

        let view_insets = context.view_insets().bottom;
        let safe = context.safe_insets();
        if let Some(fab) = self.floating_action_button.clone() {
            children.push(LayoutId::new("fab", fab.with_key("scaffold-fab")).into());
        }

        let delegate = ScaffoldLayoutDelegate {
            extend_body: self.extend_body,
            extend_body_behind_app_bar: self.extend_body_behind_app_bar,
            fab_bottom_inset: if self.resize_to_avoid_bottom_inset && view_insets != 0.0 {
                0.0
            } else {
                safe.bottom
            },
            fab_right_inset: safe.right,
        };
        let layout = CustomMultiChildLayout::new(delegate, children);

        let mut stack_children = vec![Widget::from(layout)];
        if let Some(drawer) = self.drawer.clone() {
            stack_children
                .push(drawer_slot(drawer, CrossAxisAlignment::Start).with_key("scaffold-drawer"));
        }
        if let Some(drawer) = self.end_drawer.clone() {
            let drawer = Widget::environment_scope(EndDrawerSlot, drawer);
            stack_children
                .push(drawer_slot(drawer, CrossAxisAlignment::End).with_key("scaffold-end-drawer"));
        }
        let bottom_inset = if self.resize_to_avoid_bottom_inset {
            view_insets
        } else {
            0.0
        };
        Padding::new(
            EdgeInsets::only(0.0, 0.0, 0.0, bottom_inset),
            Stack::aligned(Alignment::TOP_LEFT, stack_children),
        )
        .into()
    }
}

/// Marks what is below `Scaffold::end_drawer`, so that a `Drawer` there opens
/// from the right.
pub(super) struct EndDrawerSlot;

/// A drawer over the whole scaffold: as high as the scaffold and at most as
/// wide, at the left or right edge.
fn drawer_slot(drawer: Widget, edge: CrossAxisAlignment) -> Widget {
    Positioned::fill(
        Column::new([Expanded::new(drawer)])
            .cross_axis_alignment(edge)
            .text_direction(TextDirection::Ltr),
    )
    .into()
}

/// Places the scaffold slots like Flutter's `_ScaffoldLayout`: the app bar at
/// the top, the bottom region at the bottom, the body between them (under the
/// bottom region when `extend_body`), and the end-float FAB above the bottom
/// region with Flutter's 16 pixel margin and safe insets.
#[derive(Clone, Copy, PartialEq)]
struct ScaffoldLayoutDelegate {
    extend_body: bool,
    extend_body_behind_app_bar: bool,
    fab_bottom_inset: f32,
    fab_right_inset: f32,
}

/// Flutter's `kFloatingActionButtonMargin`.
const FAB_MARGIN: f32 = 16.0;

impl MultiChildLayoutDelegate for ScaffoldLayoutDelegate {
    fn perform_layout(&self, size: Size, children: &mut MultiChildLayoutContext<'_>) {
        let width = size.width;
        let height = size.height;
        let app_bar_height = if children.has_child("app-bar") {
            children
                .layout_child("app-bar", Constraints::new(width, width, 0.0, height))
                .height
        } else {
            0.0
        };
        let bottom_height = if children.has_child("bottom-region") {
            children
                .layout_child("bottom-region", Constraints::new(width, width, 0.0, height))
                .height
        } else {
            0.0
        };
        // The body starts under the app bar unless it extends behind it, and
        // ends above the bottom region unless it extends under it.
        let body_top = if self.extend_body_behind_app_bar {
            0.0
        } else {
            app_bar_height
        };
        let body_bottom = if self.extend_body { 0.0 } else { bottom_height };
        let body_height = (height - body_top - body_bottom).max(0.0);
        children.layout_child(
            "body",
            Constraints::new(width, width, body_height, body_height),
        );
        children.position_child("body", Offset::new(0.0, body_top));
        if children.has_child("app-bar") {
            children.position_child("app-bar", Offset::new(0.0, 0.0));
        }
        if children.has_child("bottom-region") {
            children.position_child("bottom-region", Offset::new(0.0, height - bottom_height));
        }
        if children.has_child("fab") {
            let fab = children.layout_child("fab", Constraints::loose(size));
            // `FabEndOffsetX` and `FabFloatOffsetY` of `endFloat`.
            let x = width - fab.width - FAB_MARGIN - self.fab_right_inset;
            let content_bottom = (height - bottom_height).max(0.0);
            let safe_margin = FAB_MARGIN.max(self.fab_bottom_inset - bottom_height + FAB_MARGIN);
            let y = content_bottom - fab.height - safe_margin;
            children.position_child("fab", Offset::new(x.max(0.0), y.max(0.0)));
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

impl From<Scaffold> for Widget {
    fn from(value: Scaffold) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(context, &current_control_theme(context))
        }))
    }
}

/// Flutter's `AppBar._systemOverlayStyleForBrightness`: a dark background gets
/// light status-bar icons and a light one gets dark icons. Only the status-bar
/// fields are set, as Flutter does for backward compatibility.
fn overlay_style_for_brightness(
    brightness: Brightness,
    status_bar_color: Option<Color>,
) -> SystemUiOverlayStyle {
    let style = match brightness {
        Brightness::Dark => SystemUiOverlayStyle::LIGHT,
        Brightness::Light => SystemUiOverlayStyle::DARK,
    };
    SystemUiOverlayStyle {
        status_bar_color,
        status_bar_brightness: style.status_bar_brightness,
        status_bar_icon_brightness: style.status_bar_icon_brightness,
        system_status_bar_contrast_enforced: style.system_status_bar_contrast_enforced,
        ..SystemUiOverlayStyle::default()
    }
}

use std::{rc::Rc, time::Duration};

use super::destination::{
    DestinationState, Indicator, appearing_label, destination, destination_label,
};
use crate::catalog::theme_of;
use crate::feedback::Tooltip;
use crate::surfaces::theme_ink;

use crate::material_theme::{
    ComponentThemeData, NavigationBarThemeData, NavigationComponentThemes,
};
use crate::{
    BottomNavigationBarType, K_BOTTOM_NAVIGATION_BAR_HEIGHT, NavigationDestinationLabelBehavior,
    TextButton,
};
use incular_config::{CrossAxisAlignment, EdgeInsets, MainAxisAlignment};
use incular_controls::{ButtonStyle, ControlTheme, current_control_theme};
use incular_core::{Color, Size};
use incular_widgets::{BorderRadius, Column, Container, Expanded, Padding, Row, Text, Widget};
use typed_builder::TypedBuilder;

/// The button around a navigation destination or tab: its text and 24 px
/// icons take `color` unless they state their own.
pub(crate) fn destination_button(content: impl Into<Widget>, color: Color) -> TextButton {
    TextButton::with_child(content).style(ButtonStyle::new().foreground(color).icon_size(24.0))
}

/// One destination in a [`BottomNavigationBar`].
#[derive(Clone, TypedBuilder)]
pub struct BottomNavigationBarItem {
    #[builder(setter(into))]
    pub icon: Widget,
    #[builder(setter(into))]
    pub label: String,
    #[builder(default, setter(strip_option, into))]
    pub active_icon: Option<Widget>,
    #[builder(default, setter(strip_option))]
    pub background_color: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    pub tooltip: Option<String>,
}

impl BottomNavigationBarItem {
    #[must_use]
    pub fn new(icon: impl Into<Widget>, label: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            label: label.into(),
            active_icon: None,
            background_color: None,
            tooltip: None,
        }
    }

    #[must_use]
    pub fn active_icon(mut self, icon: impl Into<Widget>) -> Self {
        self.active_icon = Some(icon.into());
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

/// A Material bottom navigation bar with controlled selection.
#[derive(Clone, TypedBuilder)]
pub struct BottomNavigationBar {
    #[builder(
        default = Vec::new(),
        setter(transform = |items: impl IntoIterator<Item = BottomNavigationBarItem>| {
            items.into_iter().collect::<Vec<_>>()
        })
    )]
    items: Vec<BottomNavigationBarItem>,
    #[builder(default)]
    current_index: usize,
    #[builder(default = BottomNavigationBarType::Fixed)]
    bar_type: BottomNavigationBarType,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(usize)>>
            where
                F: Fn(usize) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_tap: Option<Rc<dyn Fn(usize)>>,
    #[builder(default, setter(strip_option))]
    background: Option<Color>,
}

impl BottomNavigationBar {
    #[must_use]
    pub fn new(items: impl IntoIterator<Item = BottomNavigationBarItem>) -> Self {
        Self {
            items: items.into_iter().collect(),
            current_index: 0,
            bar_type: BottomNavigationBarType::Fixed,
            on_tap: None,
            background: None,
        }
    }

    #[must_use]
    pub fn current_index(mut self, index: usize) -> Self {
        self.current_index = index;
        self
    }

    #[must_use]
    pub fn bar_type(mut self, bar_type: BottomNavigationBarType) -> Self {
        self.bar_type = bar_type;
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_theme(theme, None, 0.0)
    }

    fn build_with_theme(
        &self,
        theme: &ControlTheme,
        inherited: Option<&ComponentThemeData>,
        bottom_inset: f32,
    ) -> Widget {
        let default = ComponentThemeData::default();
        let inherited = inherited.unwrap_or(&default);
        let selected = self.current_index.min(self.items.len().saturating_sub(1));
        let accent = inherited
            .selected_item_color
            .or(inherited.selected_icon_color)
            .or(inherited.label_color)
            .unwrap_or(theme.colors.accent);
        let unselected = inherited
            .unselected_item_color
            .or(inherited.unselected_label_color)
            .unwrap_or(theme.colors.foreground_muted);
        let children = self.items.iter().enumerate().map(|(index, item)| {
            let icon = if index == selected {
                item.active_icon
                    .clone()
                    .unwrap_or_else(|| item.icon.clone())
            } else {
                item.icon.clone()
            };
            let color = if index == selected {
                accent
            } else {
                unselected
            };
            let label = Text::new(item.label.clone());
            let child: Widget = Column::new([icon, label.into()])
                .spacing(2.0)
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .into();
            let mut button = destination_button(child, color);
            if let Some(on_tap) = self.on_tap.clone() {
                button = button.on_click(move || on_tap(index));
            }
            match &item.tooltip {
                Some(tooltip) => bar_tooltip(tooltip.clone(), 24.0 + 14.0, button),
                None => Widget::from(button),
            }
        });
        let row = Row::new(children)
            .spacing(
                if matches!(self.bar_type, BottomNavigationBarType::Shifting) {
                    4.0
                } else {
                    12.0
                },
            )
            .main_axis_alignment(MainAxisAlignment::SpaceEvenly)
            .cross_axis_alignment(CrossAxisAlignment::Center);
        Container::new()
            .height(
                inherited
                    .minimum_size
                    .map(|size| size.height)
                    .or_else(|| inherited.min_size.map(|size| size.height))
                    .unwrap_or(K_BOTTOM_NAVIGATION_BAR_HEIGHT)
                    + bottom_inset,
            )
            .color(
                self.background
                    .or(inherited.background_color)
                    .or(inherited.color)
                    .or(inherited.surface_color)
                    .unwrap_or(theme.colors.surface),
            )
            .padding(EdgeInsets::only(0.0, 0.0, 0.0, bottom_inset))
            .child(row)
            .into()
    }
}

impl From<BottomNavigationBar> for Widget {
    fn from(value: BottomNavigationBar) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let navigation = context.depend_on_shared::<NavigationComponentThemes>();
            value.build_with_theme(
                &current_control_theme(context),
                navigation
                    .as_ref()
                    .map(|themes| &themes.bottom_navigation_bar_theme),
                context.safe_insets().bottom,
            )
        }))
    }
}

/// A Material 3 navigation destination.
#[derive(Clone, TypedBuilder)]
pub struct NavigationDestination {
    #[builder(setter(into))]
    pub icon: Widget,
    #[builder(setter(into))]
    pub label: String,
    #[builder(default, setter(strip_option, into))]
    pub selected_icon: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    pub tooltip: Option<String>,
    /// Whether this destination accepts activation and participates in normal
    /// focus traversal.  Flutter's destination defaults to enabled.
    #[builder(default = true)]
    pub enabled: bool,
}

impl NavigationDestination {
    #[must_use]
    pub fn new(icon: impl Into<Widget>, label: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            label: label.into(),
            selected_icon: None,
            tooltip: None,
            enabled: true,
        }
    }

    #[must_use]
    pub fn selected_icon(mut self, icon: impl Into<Widget>) -> Self {
        self.selected_icon = Some(icon.into());
        self
    }

    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    #[must_use]
    pub fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }

    #[must_use]
    pub fn disabled(self, value: bool) -> Self {
        self.enabled(!value)
    }
}

/// Material 3 navigation bar.  Selection is controlled by the application in
/// the same way as Flutter's `NavigationBar.selectedIndex`.
#[derive(Clone, TypedBuilder)]
pub struct NavigationBar {
    #[builder(
        default = Vec::new(),
        setter(transform = |destinations: impl IntoIterator<Item = NavigationDestination>| {
            destinations.into_iter().collect::<Vec<_>>()
        })
    )]
    destinations: Vec<NavigationDestination>,
    #[builder(default)]
    selected_index: usize,
    #[builder(default = NavigationDestinationLabelBehavior::AlwaysShow)]
    label_behavior: NavigationDestinationLabelBehavior,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(usize)>>
            where
                F: Fn(usize) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_destination_selected: Option<Rc<dyn Fn(usize)>>,
    #[builder(default, setter(strip_option))]
    background_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    indicator_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    height: Option<f32>,
    /// How long a selection takes to show. Defaults to 500 ms.
    #[builder(default = Self::ANIMATION_DURATION)]
    animation_duration: Duration,
}

impl NavigationBar {
    const ANIMATION_DURATION: Duration = Duration::from_millis(500);

    #[must_use]
    pub fn new(destinations: impl IntoIterator<Item = NavigationDestination>) -> Self {
        Self {
            destinations: destinations.into_iter().collect(),
            selected_index: 0,
            label_behavior: NavigationDestinationLabelBehavior::AlwaysShow,
            on_destination_selected: None,
            background_color: None,
            indicator_color: None,
            height: None,
            animation_duration: Self::ANIMATION_DURATION,
        }
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// The color of the pill behind the selected destination's icon.
    #[must_use]
    pub fn indicator_color(mut self, color: Color) -> Self {
        self.indicator_color = Some(color);
        self
    }

    /// The bar's height without the bottom safe area. Defaults to 80.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(0.0));
        self
    }

    /// How long a selection takes to show. Defaults to 500 ms.
    #[must_use]
    pub fn animation_duration(mut self, duration: Duration) -> Self {
        self.animation_duration = duration;
        self
    }

    #[must_use]
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    #[must_use]
    pub fn label_behavior(mut self, behavior: NavigationDestinationLabelBehavior) -> Self {
        self.label_behavior = behavior;
        self
    }

    #[must_use]
    pub fn on_destination_selected(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(callback));
        self
    }

    fn build(&self, context: &incular_widgets::BuildContext<'_>) -> Widget {
        let navigation = context.depend_on_shared::<NavigationComponentThemes>();
        let default = NavigationBarThemeData::default();
        // Flutter adds the bottom safe area to the bar height and keeps its content
        // above it.
        let bottom_inset = context.safe_insets().bottom;
        let inherited = navigation
            .as_ref()
            .map_or(&default, |themes| &themes.navigation_bar_theme);
        let theme = theme_of(context);
        let colors = &theme.core().color_scheme;
        let selected = self
            .selected_index
            .min(self.destinations.len().saturating_sub(1));
        let children = self.destinations.iter().enumerate().map(|(index, item)| {
            let state = DestinationState {
                selected: index == selected,
                enabled: item.enabled,
            };
            let item = item.clone();
            let icon_color = state.color(
                inherited
                    .selected_icon_color
                    .or(inherited.selected_item_color)
                    .unwrap_or(colors.on_secondary_container),
                inherited
                    .icon_color
                    .or(inherited.unselected_item_color)
                    .unwrap_or(colors.on_surface_variant),
            );
            let label_color = state.color(
                inherited
                    .label_color
                    .or(inherited.selected_item_color)
                    .unwrap_or(colors.on_surface),
                inherited
                    .unselected_label_color
                    .or(inherited.unselected_item_color)
                    .unwrap_or(colors.on_surface_variant),
            );
            let indicator = Indicator {
                size: Size::new(64.0, 32.0),
                color: Some(
                    self.indicator_color
                        .or(inherited.indicator_color)
                        .unwrap_or(colors.secondary_container),
                ),
                duration: self.animation_duration,
                ink: theme_ink(&theme, BorderRadius::ZERO),
            };
            let on_tap = self
                .on_destination_selected
                .clone()
                .map(|callback| Rc::new(move || callback(index)) as Rc<dyn Fn()>);
            let behavior = self.label_behavior;
            let theme = theme.clone();
            let semantic_label = item.tooltip.clone().unwrap_or_else(|| item.label.clone());
            let tooltip = semantic_label.clone();
            let destination = destination(semantic_label, state, on_tap, move |ink| {
                let icon = state.icon(&item.icon, item.selected_icon.as_ref(), icon_color);
                let icon = indicator.behind(icon, state, ink);
                let style = &theme.core().text_theme.label_medium;
                let label = Padding::new(
                    EdgeInsets::only(0.0, 4.0, 0.0, 0.0),
                    destination_label(&item.label, style, label_color),
                )
                .into();
                let mut column = vec![icon];
                match behavior {
                    NavigationDestinationLabelBehavior::AlwaysShow => column.push(label),
                    NavigationDestinationLabelBehavior::OnlyShowSelected => {
                        column.push(appearing_label(label, state.selected, indicator.duration));
                    }
                    NavigationDestinationLabelBehavior::AlwaysHide => {}
                }
                Column::new(column)
                    .main_axis_alignment(MainAxisAlignment::Center)
                    .cross_axis_alignment(CrossAxisAlignment::Center)
                    .into()
            });
            Expanded::new(bar_tooltip(tooltip, 42.0, destination))
        });
        let height = self
            .height
            .or_else(|| inherited.minimum_size.map(|size| size.height))
            .or_else(|| inherited.min_size.map(|size| size.height))
            .unwrap_or(80.0);
        Container::new()
            .height(height + bottom_inset)
            .color(
                self.background_color
                    .or(inherited.background_color)
                    .or(inherited.color)
                    .or(inherited.surface_color)
                    .unwrap_or(colors.surface_container),
            )
            .padding(EdgeInsets::only(0.0, 0.0, 0.0, bottom_inset))
            .child(Row::new(children).cross_axis_alignment(CrossAxisAlignment::Stretch))
            .into()
    }
}

impl From<NavigationBar> for Widget {
    fn from(value: NavigationBar) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(context)
        }))
    }
}

/// The tooltip of an item in a bar at the bottom: above it, and only for the
/// eyes, because the item says its label itself.
fn bar_tooltip(message: String, vertical_offset: f32, item: impl Into<Widget>) -> Widget {
    Tooltip::new(message, item)
        .prefer_below(false)
        .vertical_offset(vertical_offset)
        .exclude_from_semantics(true)
        .into()
}

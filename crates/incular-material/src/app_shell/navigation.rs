use std::{rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::{AlignmentDirectional, CrossAxisAlignment, EdgeInsets, MainAxisSize};
use incular_controls::ink::InkStyle;
use incular_core::{Color, Size};
use incular_widgets::{
    Align, Alignment, BorderRadius, BuildContext, Center, ClipRect, Column, Container, Expanded,
    LayoutBuilder, ListView, Opacity, Padding, Row, SizedBox, TweenAnimationBuilder, Widget,
};
use typed_builder::TypedBuilder;

use crate::NavigationRailLabelType;
use crate::catalog::theme_of;
use crate::material_theme::{ComponentThemeData, NavigationComponentThemes, helpers::alpha};
use crate::navigation::destination::{
    DestinationState, Indicator, appearing_label, destination, destination_label,
};
use crate::surfaces::theme_ink;

/// `kThemeAnimationDuration`.
const RAIL_DURATION: Duration = Duration::from_millis(200);
/// `NavigationDrawer`'s `_SelectableAnimatedBuilder`.
const DRAWER_DURATION: Duration = Duration::from_millis(500);
/// `_verticalDestinationSpacingM3`.
const DESTINATION_SPACING: f32 = 12.0;
/// `_verticalIconLabelSpacingM3`.
const ICON_LABEL_SPACING: f32 = 4.0;
/// `_verticalSpacer`.
const RAIL_PADDING: f32 = 8.0;

/// A single destination shown by [`NavigationRail`].
#[derive(Clone, TypedBuilder)]
pub struct NavigationRailDestination {
    #[builder(setter(into))]
    pub icon: Widget,
    #[builder(setter(into))]
    pub label: String,
    #[builder(default, setter(strip_option, into))]
    pub selected_icon: Option<Widget>,
    #[builder(default = true)]
    pub enabled: bool,
}

impl NavigationRailDestination {
    #[must_use]
    pub fn new(icon: impl Into<Widget>, label: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            label: label.into(),
            selected_icon: None,
            enabled: true,
        }
    }

    #[must_use]
    pub fn selected_icon(mut self, icon: impl Into<Widget>) -> Self {
        self.selected_icon = Some(icon.into());
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Material navigation rail with retained destination activation callbacks.
#[derive(Clone, TypedBuilder)]
pub struct NavigationRail {
    #[builder(
        default = Vec::new(),
        setter(transform = |destinations: impl IntoIterator<Item = NavigationRailDestination>| {
            destinations.into_iter().collect::<Vec<_>>()
        })
    )]
    destinations: Vec<NavigationRailDestination>,
    #[builder(default)]
    selected_index: usize,
    #[builder(default = crate::NavigationRailLabelType::None)]
    label_type: crate::NavigationRailLabelType,
    #[builder(default)]
    extended: bool,
    #[builder(default = 80.0, setter(transform = |width: f32| width.max(0.0)))]
    min_width: f32,
    #[builder(default = 256.0, setter(transform = |width: f32| width.max(0.0)))]
    min_extended_width: f32,
    #[builder(default, setter(strip_option))]
    background: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    leading: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    trailing: Option<Widget>,
    /// Where the destinations are between the top, -1, and the bottom, 1.
    #[builder(default = -1.0)]
    group_alignment: f32,
    /// Whether a pill marks the selected destination.
    #[builder(default = true)]
    use_indicator: bool,
    #[builder(default, setter(strip_option))]
    indicator_color: Option<Color>,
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
}

impl NavigationRail {
    #[must_use]
    pub fn new(destinations: impl IntoIterator<Item = NavigationRailDestination>) -> Self {
        Self {
            destinations: destinations.into_iter().collect(),
            selected_index: 0,
            label_type: crate::NavigationRailLabelType::None,
            extended: false,
            min_width: 80.0,
            min_extended_width: 256.0,
            background: None,
            leading: None,
            trailing: None,
            group_alignment: -1.0,
            use_indicator: true,
            indicator_color: None,
            on_destination_selected: None,
        }
    }

    #[must_use]
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    #[must_use]
    pub fn label_type(mut self, label_type: crate::NavigationRailLabelType) -> Self {
        self.label_type = label_type;
        self
    }

    #[must_use]
    pub fn extended(mut self, extended: bool) -> Self {
        self.extended = extended;
        self
    }

    #[must_use]
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width.max(0.0);
        self
    }

    #[must_use]
    pub fn min_extended_width(mut self, width: f32) -> Self {
        self.min_extended_width = width.max(self.min_width);
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    #[must_use]
    pub fn leading(mut self, child: impl Into<Widget>) -> Self {
        self.leading = Some(child.into());
        self
    }

    #[must_use]
    pub fn trailing(mut self, child: impl Into<Widget>) -> Self {
        self.trailing = Some(child.into());
        self
    }

    /// Where the destinations are between the top, -1, the default, and the
    /// bottom, 1.
    #[must_use]
    pub fn group_alignment(mut self, alignment: f32) -> Self {
        self.group_alignment = alignment;
        self
    }

    /// Whether a pill marks the selected destination. Defaults to true.
    #[must_use]
    pub fn use_indicator(mut self, value: bool) -> Self {
        self.use_indicator = value;
        self
    }

    #[must_use]
    pub fn indicator_color(mut self, color: Color) -> Self {
        self.indicator_color = Some(color);
        self
    }

    #[must_use]
    pub fn on_destination_selected(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(callback));
        self
    }

    /// `_RailDestination`s in a column, `extension` of the way from the narrow
    /// rail to the wide one.
    fn build(&self, context: &BuildContext<'_>, extension: f32) -> Widget {
        let navigation = context.depend_on_shared::<NavigationComponentThemes>();
        let default = ComponentThemeData::default();
        let inherited = navigation
            .as_ref()
            .map_or(&default, |themes| &themes.navigation_rail_theme);
        let theme = theme_of(context);
        let colors = &theme.core().color_scheme;
        let selected = self
            .selected_index
            .min(self.destinations.len().saturating_sub(1));
        let min_width = inherited
            .minimum_size
            .or(inherited.min_size)
            .map_or(self.min_width, |size| size.width);
        let extended_width = inherited
            .maximum_size
            .map_or(self.min_extended_width, |size| size.width)
            .max(min_width);
        let width = min_width + (extended_width - min_width) * extension;
        let label_type = if extension > 0.0 {
            NavigationRailLabelType::None
        } else {
            self.label_type
        };
        let destinations = self.destinations.iter().enumerate().map(|(index, item)| {
            let state = DestinationState {
                selected: index == selected,
                enabled: item.enabled,
            };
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
                    .unwrap_or(colors.on_surface),
            );
            let indicator = Indicator {
                size: Size::new(56.0, 32.0),
                color: self.use_indicator.then(|| {
                    self.indicator_color
                        .or(inherited.indicator_color)
                        .unwrap_or(colors.secondary_container)
                }),
                duration: RAIL_DURATION,
                ink: InkStyle {
                    hover: alpha(colors.primary, 0.04),
                    highlight: Color::TRANSPARENT,
                    splash: alpha(colors.primary, 0.12),
                    ..theme_ink(&theme, BorderRadius::ZERO)
                },
            };
            let on_tap = self
                .on_destination_selected
                .clone()
                .map(|callback| Rc::new(move || callback(index)) as Rc<dyn Fn()>);
            let (item, theme) = (item.clone(), theme.clone());
            destination(item.label.clone(), state, on_tap, move |ink| {
                let icon = state.icon(&item.icon, item.selected_icon.as_ref(), icon_color);
                let icon = indicator.behind(icon, state, ink);
                let style = &theme.core().text_theme.label_medium;
                let label = destination_label(&item.label, style, label_color);
                if label_type == NavigationRailLabelType::None {
                    let icon: Widget = SizedBox::new()
                        .width(min_width)
                        .height(32.0 + DESTINATION_SPACING)
                        .child(Center::new(icon))
                        .into();
                    if extension == 0.0 {
                        return icon;
                    }
                    let label = Padding::new(EdgeInsets::only(0.0, 0.0, 8.0, 0.0), label);
                    let label = Align::new(
                        AlignmentDirectional::CENTER_START,
                        Opacity::new(extension, label),
                    )
                    .height_factor(1.0);
                    return ClipRect::new(Row::new([icon, Expanded::new(label).into()])).into();
                }
                let label =
                    Padding::new(EdgeInsets::only(0.0, ICON_LABEL_SPACING, 0.0, 0.0), label);
                let label = if label_type == NavigationRailLabelType::All {
                    label.into()
                } else {
                    appearing_label(label.into(), state.selected, RAIL_DURATION)
                };
                let column = Column::new([icon, label])
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Center);
                Padding::new(
                    EdgeInsets::only(8.0, 0.0, 8.0, DESTINATION_SPACING),
                    Center::new(column).height_factor(1.0),
                )
                .into()
            })
        });
        let mut group = Vec::with_capacity(self.destinations.len() + 1);
        group.extend(destinations);
        group.extend(self.trailing.clone());
        let mut children = vec![SizedBox::new().height(RAIL_PADDING).into()];
        if let Some(leading) = self.leading.clone() {
            children.push(leading);
            children.push(SizedBox::new().height(RAIL_PADDING).into());
        }
        children.push(
            Expanded::new(Align::new(
                Alignment::new(0.0, self.group_alignment),
                Column::new(group).main_axis_size(MainAxisSize::Min),
            ))
            .into(),
        );
        Container::new()
            .width(width)
            .padding(inherited.padding.unwrap_or(EdgeInsets::ZERO))
            .color(
                self.background
                    .or(inherited.background_color)
                    .or(inherited.color)
                    .or(inherited.surface_color)
                    .unwrap_or(colors.surface),
            )
            .child(Column::new(children))
            .into()
    }
}

impl Default for NavigationRail {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl From<NavigationRail> for Widget {
    fn from(value: NavigationRail) -> Self {
        // The rail widens and narrows over `kThemeAnimationDuration`.
        let extension = if value.extended { 1.0 } else { 0.0 };
        TweenAnimationBuilder::new(extension, RAIL_DURATION, move |context, extension, _| {
            value.build(context, extension)
        })
        .curve(Curve::EaseInOut)
        .into()
    }
}

/// A single destination shown by [`NavigationDrawer`].
#[derive(Clone, TypedBuilder)]
pub struct NavigationDrawerDestination {
    #[builder(setter(into))]
    pub icon: Widget,
    #[builder(setter(into))]
    pub label: String,
    #[builder(default, setter(strip_option, into))]
    pub selected_icon: Option<Widget>,
    #[builder(default = true)]
    pub enabled: bool,
}

impl NavigationDrawerDestination {
    #[must_use]
    pub fn new(icon: impl Into<Widget>, label: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            label: label.into(),
            selected_icon: None,
            enabled: true,
        }
    }

    #[must_use]
    pub fn selected_icon(mut self, icon: impl Into<Widget>) -> Self {
        self.selected_icon = Some(icon.into());
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Material navigation drawer with destination selection and arbitrary header
/// or extra children. The destinations scroll below the header when they do
/// not fit.
#[derive(Clone, TypedBuilder)]
pub struct NavigationDrawer {
    #[builder(
        default = Vec::new(),
        setter(transform = |destinations: impl IntoIterator<Item = NavigationDrawerDestination>| {
            destinations.into_iter().collect::<Vec<_>>()
        })
    )]
    destinations: Vec<NavigationDrawerDestination>,
    #[builder(
        default = Vec::new(),
        setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
            children.into_iter().map(Into::into).collect::<Vec<Widget>>()
        })
    )]
    children: Vec<Widget>,
    #[builder(default)]
    selected_index: usize,
    /// Flutter's NavigationDrawer is a `Drawer`, 304 wide.
    #[builder(default = 304.0, setter(transform = |width: f32| width.max(0.0)))]
    width: f32,
    #[builder(default, setter(strip_option))]
    background: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    header: Option<Widget>,
    #[builder(default, setter(strip_option))]
    indicator_color: Option<Color>,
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
}

impl NavigationDrawer {
    #[must_use]
    pub fn new(destinations: impl IntoIterator<Item = NavigationDrawerDestination>) -> Self {
        Self {
            destinations: destinations.into_iter().collect(),
            children: Vec::new(),
            selected_index: 0,
            width: 304.0,
            background: None,
            header: None,
            indicator_color: None,
            on_destination_selected: None,
        }
    }

    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        self.children = children.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn header(mut self, header: impl Into<Widget>) -> Self {
        self.header = Some(header.into());
        self
    }

    #[must_use]
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(0.0);
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    #[must_use]
    pub fn indicator_color(mut self, color: Color) -> Self {
        self.indicator_color = Some(color);
        self
    }

    #[must_use]
    pub fn on_destination_selected(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(callback));
        self
    }

    fn build(&self, context: &BuildContext<'_>) -> Widget {
        let navigation = context.depend_on_shared::<NavigationComponentThemes>();
        let default = ComponentThemeData::default();
        let inherited = navigation
            .as_ref()
            .map_or(&default, |themes| &themes.navigation_drawer_theme);
        let theme = theme_of(context);
        let colors = &theme.core().color_scheme;
        let selected = self
            .selected_index
            .min(self.destinations.len().saturating_sub(1));
        let padding = inherited
            .padding
            .unwrap_or_else(|| EdgeInsets::symmetric(12.0, 0.0));
        let width = inherited
            .minimum_size
            .or(inherited.min_size)
            .map_or(self.width, |size| size.width);
        let mut children = Vec::with_capacity(self.children.len() + self.destinations.len());
        children.extend(self.children.iter().cloned());
        children.extend(self.destinations.iter().enumerate().map(|(index, item)| {
            let state = DestinationState {
                selected: index == selected,
                enabled: item.enabled,
            };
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
                    .unwrap_or(colors.on_secondary_container),
                inherited
                    .unselected_label_color
                    .or(inherited.unselected_item_color)
                    .unwrap_or(colors.on_surface_variant),
            );
            let indicator = Indicator {
                size: Size::new(
                    (width - padding.left - padding.right).clamp(0.0, 336.0),
                    56.0,
                ),
                color: Some(
                    self.indicator_color
                        .or(inherited.indicator_color)
                        .unwrap_or(colors.secondary_container),
                ),
                duration: DRAWER_DURATION,
                ink: InkStyle {
                    highlight: Color::TRANSPARENT,
                    ..theme_ink(&theme, BorderRadius::ZERO)
                },
            };
            let on_tap = self
                .on_destination_selected
                .clone()
                .map(|callback| Rc::new(move || callback(index)) as Rc<dyn Fn()>);
            let (item, theme) = (item.clone(), theme.clone());
            let tile = destination(item.label.clone(), state, on_tap, move |ink| {
                let style = &theme.core().text_theme.label_large;
                let row = Row::new([
                    SizedBox::new().width(16.0).into(),
                    state.icon(&item.icon, item.selected_icon.as_ref(), icon_color),
                    SizedBox::new().width(12.0).into(),
                    Expanded::new(destination_label(&item.label, style, label_color)).into(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Center);
                indicator.behind(row.into(), state, ink)
            });
            Padding::new(padding, tile).into()
        }));
        Container::new()
            .width(width)
            .color(
                self.background
                    .or(inherited.background_color)
                    .or(inherited.color)
                    .or(inherited.surface_color)
                    .unwrap_or(colors.surface_container_low),
            )
            .child(self.content(children))
            .into()
    }

    fn content(&self, children: Vec<Widget>) -> LayoutBuilder {
        let header = self.header.clone();
        LayoutBuilder::new(move |_, constraints| {
            let rows = header.iter().cloned();
            // Within something that scrolls itself, everything fits.
            let column = if constraints.max_height().is_finite() {
                let list = ListView::new(children.clone()).primary(false);
                Column::new(rows.chain([Expanded::new(list).into()]))
            } else {
                Column::new(rows.chain(children.iter().cloned()))
            };
            column
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into()
        })
    }
}

impl Default for NavigationDrawer {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl From<NavigationDrawer> for Widget {
    fn from(value: NavigationDrawer) -> Self {
        incular_widgets::Builder::new(move |context| value.build(context)).into()
    }
}

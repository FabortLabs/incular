//! Flutter's `ExpansionTile`/`ExpansibleController` and
//! `ExpansionPanel`/`ExpansionPanelList`.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{AnimationController, AnimationStatus, Curve};
use incular_config::{Alignment, CrossAxisAlignment, EdgeInsets, MainAxisSize};
use incular_core::{Color, Lerp};
use incular_widgets::{
    Align, AnimatedBuilder, AnimatedContainer, AnimatedCrossFade, AnimatedRotation, Border,
    BorderSide, BoxDecoration, BuildContext, ClipRect, Column, Container, CrossFadeState, Expanded,
    GestureDetector, Icon, Row, SizedBox, Text, Transform, Widget,
};

use super::{Revision, theme_of};
use crate::material_theme::helpers::alpha;
use crate::{Icons, ListTile};

/// `_kExpand`: the expansion animation's duration.
const EXPAND_DURATION: Duration = Duration::from_millis(200);
type ExpansionCallback = Rc<dyn Fn(bool)>;

/// Flutter's `ExpansionTileController` (`ExpansibleController`).
#[derive(Clone, Default)]
pub struct ExpansionTileController {
    expanded: Rc<Cell<bool>>,
    revision: Revision,
    on_change: Rc<std::cell::RefCell<Option<ExpansionCallback>>>,
}

impl ExpansionTileController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_expanded(&self) -> bool {
        self.expanded.get()
    }

    pub fn expand(&self) {
        self.set_expanded(true);
    }

    pub fn collapse(&self) {
        self.set_expanded(false);
    }

    pub fn toggle(&self) {
        self.set_expanded(!self.is_expanded());
    }

    fn set_expanded(&self, expanded: bool) {
        if self.expanded.replace(expanded) != expanded {
            self.revision.bump();
            let callback = self.on_change.borrow().clone();
            if let Some(callback) = callback {
                callback(expanded);
            }
        }
    }
}

/// Flutter's `ExpansionTile`: a [`ListTile`] that shows its children when
/// expanded, its trailing chevron turning half a turn.
#[derive(Clone)]
pub struct ExpansionTile {
    title: Widget,
    subtitle: Option<Widget>,
    leading: Option<Widget>,
    trailing: Option<Widget>,
    children: Vec<Widget>,
    controller: Option<ExpansionTileController>,
    initially_expanded: bool,
    on_expansion_changed: Option<Rc<dyn Fn(bool)>>,
    tile_padding: Option<EdgeInsets>,
    children_padding: EdgeInsets,
    expanded_cross_axis_alignment: CrossAxisAlignment,
    background_color: Option<Color>,
    collapsed_background_color: Option<Color>,
    icon_color: Option<Color>,
    collapsed_icon_color: Option<Color>,
}

impl ExpansionTile {
    #[must_use]
    pub fn new(title: impl Into<Widget>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            leading: None,
            trailing: None,
            children: Vec::new(),
            controller: None,
            initially_expanded: false,
            on_expansion_changed: None,
            tile_padding: None,
            children_padding: EdgeInsets::zero(),
            expanded_cross_axis_alignment: CrossAxisAlignment::Center,
            background_color: None,
            collapsed_background_color: None,
            icon_color: None,
            collapsed_icon_color: None,
        }
    }

    #[must_use]
    pub fn text(title: impl Into<String>) -> Self {
        Self::new(Text::new(title))
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Widget>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    #[must_use]
    pub fn leading(mut self, leading: impl Into<Widget>) -> Self {
        self.leading = Some(leading.into());
        self
    }

    /// Replaces the rotating chevron.
    #[must_use]
    pub fn trailing(mut self, trailing: impl Into<Widget>) -> Self {
        self.trailing = Some(trailing.into());
        self
    }

    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        self.children = children.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn controller(mut self, controller: ExpansionTileController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Whether the tile starts expanded. Later changes have no effect.
    #[must_use]
    pub fn initially_expanded(mut self, expanded: bool) -> Self {
        self.initially_expanded = expanded;
        self
    }

    #[must_use]
    pub fn on_expansion_changed(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_expansion_changed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn tile_padding(mut self, padding: EdgeInsets) -> Self {
        self.tile_padding = Some(padding);
        self
    }

    #[must_use]
    pub fn children_padding(mut self, padding: EdgeInsets) -> Self {
        self.children_padding = padding;
        self
    }

    #[must_use]
    pub fn expanded_cross_axis_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.expanded_cross_axis_alignment = alignment;
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn collapsed_background_color(mut self, color: Color) -> Self {
        self.collapsed_background_color = Some(color);
        self
    }

    #[must_use]
    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = Some(color);
        self
    }

    #[must_use]
    pub fn collapsed_icon_color(mut self, color: Color) -> Self {
        self.collapsed_icon_color = Some(color);
        self
    }
}

/// `_ExpansionTileState`: what outlives a rebuild around the tile.
struct ExpansionTileState {
    controller: ExpansionTileController,
    /// 0 while collapsed and 1 while expanded.
    animation: AnimationController,
}

impl From<ExpansionTile> for Widget {
    fn from(tile: ExpansionTile) -> Self {
        let init = {
            let controller = tile.controller.clone();
            let initially_expanded = tile.initially_expanded;
            move || {
                let controller = controller.clone().unwrap_or_default();
                if initially_expanded {
                    controller.expanded.set(true);
                }
                let animation = AnimationController::new(EXPAND_DURATION);
                if controller.is_expanded() {
                    animation.set_value(1.);
                }
                ExpansionTileState {
                    controller,
                    animation,
                }
            }
        };
        let tile = Rc::new(tile);
        Widget::with_mounted_value(init, move |state, _| {
            let controller = tile
                .controller
                .clone()
                .unwrap_or_else(|| state.controller.clone());
            *controller.on_change.borrow_mut() = tile.on_expansion_changed.clone();
            let (tile, animation) = (tile.clone(), state.animation.clone());
            Widget::stateful_builder(controller.revision.cell(), move |_| {
                let expanding = matches!(
                    animation.status(),
                    AnimationStatus::Forward | AnimationStatus::Completed
                );
                match (controller.is_expanded(), expanding) {
                    (true, false) => drop(animation.forward_on_next_tick()),
                    (false, true) => drop(animation.reverse_on_next_tick()),
                    _ => {}
                }
                let (tile, controller) = (tile.clone(), controller.clone());
                let progress = animation.clone();
                AnimatedBuilder::new(animation.clone(), move |context, _| {
                    tile.build(&controller, progress.value(), context)
                })
                .into()
            })
        })
    }
}

impl ExpansionTile {
    /// `_buildChildren`, `progress` of the way from collapsed to expanded.
    fn build(
        &self,
        controller: &ExpansionTileController,
        progress: f32,
        context: &BuildContext<'_>,
    ) -> Widget {
        let theme = theme_of(context);
        let scheme = &theme.core().color_scheme;
        let eased_in = Curve::EaseIn.apply(progress);
        let eased_out = Curve::EaseOut.apply(progress);
        // `_ExpansionTileDefaultsM3`: icon `primary` when expanded,
        // `onSurfaceVariant` when collapsed.
        let icon_color = self
            .collapsed_icon_color
            .unwrap_or(scheme.on_surface_variant)
            .lerp(&self.icon_color.unwrap_or(scheme.primary), eased_in);
        let trailing = self.trailing.clone().unwrap_or_else(|| {
            Transform::rotation(
                eased_in * std::f32::consts::PI,
                Icon::new(Icons::EXPAND_MORE).brush(icon_color),
            )
            .into()
        });
        let toggled = controller.clone();
        let mut list_tile = ListTile::new(self.title.clone())
            .trailing(trailing)
            .on_tap(move || toggled.toggle());
        if let Some(subtitle) = &self.subtitle {
            list_tile = list_tile.subtitle(subtitle.clone());
        }
        if let Some(leading) = &self.leading {
            list_tile = list_tile.leading(leading.clone());
        }
        if let Some(padding) = self.tile_padding {
            list_tile = list_tile.content_padding(padding);
        }
        let mut column = vec![Widget::from(list_tile)];
        if controller.is_expanded() || progress > 0. {
            let children = Container::new().padding(self.children_padding).child(
                Column::new(self.children.clone())
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(self.expanded_cross_axis_alignment),
            );
            column.push(
                ClipRect::new(Align::new(Alignment::CENTER, children).height_factor(eased_in))
                    .into(),
            );
        }
        let background = |color: Option<Color>| color.unwrap_or(Color::TRANSPARENT);
        let divider = theme.colors().divider_color;
        let line = BorderSide::solid(alpha(divider, 0.).lerp(&divider, eased_out), 1.);
        Container::new()
            .decoration(
                BoxDecoration::new()
                    .color(
                        background(self.collapsed_background_color)
                            .lerp(&background(self.background_color), eased_out),
                    )
                    .border(Border::only(
                        line,
                        BorderSide::none(),
                        line,
                        BorderSide::none(),
                    )),
            )
            .child(
                Column::new(column)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
            )
            .into()
    }
}

type HeaderBuilder = Rc<dyn Fn(bool) -> Widget>;

/// Flutter's `ExpansionPanel`.
#[derive(Clone)]
pub struct ExpansionPanel {
    pub header_builder: HeaderBuilder,
    pub body: Widget,
    pub is_expanded: bool,
    pub can_tap_on_header: bool,
    pub background_color: Option<Color>,
}

impl ExpansionPanel {
    #[must_use]
    pub fn new(header_builder: impl Fn(bool) -> Widget + 'static, body: impl Into<Widget>) -> Self {
        Self {
            header_builder: Rc::new(header_builder),
            body: body.into(),
            is_expanded: false,
            can_tap_on_header: false,
            background_color: None,
        }
    }

    #[must_use]
    pub fn is_expanded(mut self, expanded: bool) -> Self {
        self.is_expanded = expanded;
        self
    }

    #[must_use]
    pub fn can_tap_on_header(mut self, can_tap: bool) -> Self {
        self.can_tap_on_header = can_tap;
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

/// Flutter's `ExpansionPanelList`: elevated panels separated by dividers,
/// each with an expand icon; expanded panels gain a gap around them.
#[derive(Clone)]
pub struct ExpansionPanelList {
    children: Vec<ExpansionPanel>,
    expansion_callback: Option<Rc<dyn Fn(usize, bool)>>,
    elevation: f32,
    expanded_header_padding: EdgeInsets,
    divider_color: Option<Color>,
}

/// `_kPanelHeaderCollapsedHeight`, `_kPanelHeaderExpandedHeight`.
const PANEL_HEADER_COLLAPSED_HEIGHT: f32 = 48.;
const PANEL_HEADER_EXPANDED_HEIGHT: f32 = 64.;
/// `kExpandedEdgeInsets`... the gap `MergeableMaterial` opens around an
/// expanded panel.
const PANEL_GAP: f32 = 16.;

impl ExpansionPanelList {
    #[must_use]
    pub fn new(children: impl IntoIterator<Item = ExpansionPanel>) -> Self {
        Self {
            children: children.into_iter().collect(),
            expansion_callback: None,
            elevation: 2.,
            expanded_header_padding: EdgeInsets::symmetric(
                0.,
                (PANEL_HEADER_EXPANDED_HEIGHT - PANEL_HEADER_COLLAPSED_HEIGHT) / 2.,
            ),
            divider_color: None,
        }
    }

    /// Called with the panel index and whether it is now expanded.
    #[must_use]
    pub fn expansion_callback(mut self, callback: impl Fn(usize, bool) + 'static) -> Self {
        self.expansion_callback = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = elevation;
        self
    }

    #[must_use]
    pub fn expanded_header_padding(mut self, padding: EdgeInsets) -> Self {
        self.expanded_header_padding = padding;
        self
    }

    #[must_use]
    pub fn divider_color(mut self, color: Color) -> Self {
        self.divider_color = Some(color);
        self
    }
}

impl From<ExpansionPanelList> for Widget {
    fn from(list: ExpansionPanelList) -> Self {
        incular_widgets::Builder::new(move |context| {
            let theme = theme_of(context);
            let scheme = &theme.core().color_scheme;
            let mut items: Vec<Widget> = Vec::with_capacity(list.children.len());
            let count = list.children.len();
            for (index, panel) in list.children.iter().enumerate() {
                let expanded = panel.is_expanded;
                let toggle = list
                    .expansion_callback
                    .clone()
                    .map(|callback| Rc::new(move || callback(index, !expanded)) as Rc<dyn Fn()>);
                // `ExpandIcon`: 24px in a 48px button, `onSurface` at 54%.
                let icon: Widget = AnimatedRotation::new(
                    if expanded { 0.5 } else { 0. },
                    EXPAND_DURATION,
                    Icon::new(Icons::EXPAND_MORE).brush(alpha(scheme.on_surface, 0.54)),
                )
                .into();
                let icon: Widget = SizedBox::new()
                    .width(48.)
                    .height(48.)
                    .child(incular_widgets::Center::new(icon))
                    .into();
                let icon = match (&toggle, panel.can_tap_on_header) {
                    (Some(toggle), false) => {
                        let toggle = toggle.clone();
                        GestureDetector::new(icon).on_tap(move || toggle()).into()
                    }
                    _ => icon,
                };
                let header_content: Widget = Container::new()
                    .padding(if expanded {
                        list.expanded_header_padding
                    } else {
                        EdgeInsets::zero()
                    })
                    .constraints(incular_config::Constraints::new(
                        0.,
                        f32::INFINITY,
                        PANEL_HEADER_COLLAPSED_HEIGHT,
                        f32::INFINITY,
                    ))
                    .child((panel.header_builder)(expanded))
                    .into();
                let header: Widget = Row::new([
                    Widget::from(Expanded::new(header_content)),
                    Container::new()
                        .margin(EdgeInsets::only(0., 0., 8., 0.))
                        .child(icon)
                        .into(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .into();
                let header = match (toggle, panel.can_tap_on_header) {
                    (Some(toggle), true) => {
                        GestureDetector::new(header).on_tap(move || toggle()).into()
                    }
                    _ => header,
                };
                let body = AnimatedCrossFade::new(
                    SizedBox::new().height(0.),
                    panel.body.clone(),
                    if expanded {
                        CrossFadeState::ShowSecond
                    } else {
                        CrossFadeState::ShowFirst
                    },
                    EXPAND_DURATION,
                )
                .first_curve(Curve::Interval {
                    begin: 0.,
                    end: 0.6,
                    curve: &Curve::FastOutSlowIn,
                })
                .second_curve(Curve::Interval {
                    begin: 0.4,
                    end: 1.,
                    curve: &Curve::FastOutSlowIn,
                })
                .size_curve(Curve::FastOutSlowIn);
                let mut panel_widget = Container::new().child(
                    Column::new([header, body.into()])
                        .main_axis_size(MainAxisSize::Min)
                        .cross_axis_alignment(CrossAxisAlignment::Stretch),
                );
                if let Some(color) = panel.background_color {
                    panel_widget = panel_widget.color(color);
                }
                items.push(panel_widget.into());
                if index + 1 == count {
                    continue;
                }
                // `MergeableMaterial`: a gap on both sides of an expanded
                // panel, a divider between two collapsed ones.
                let apart = expanded || list.children[index + 1].is_expanded;
                items.push(
                    AnimatedContainer::new(EXPAND_DURATION)
                        .curve(Curve::FastOutSlowIn)
                        .height(if apart { PANEL_GAP } else { 1. })
                        .color(if apart {
                            Color::TRANSPARENT
                        } else {
                            list.divider_color.unwrap_or(theme.colors().divider_color)
                        })
                        .into(),
                );
            }
            crate::Material::new(
                Column::new(items)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
            )
            .color(theme.colors().card_color)
            .elevation(list.elevation)
            .into()
        })
        .into()
    }
}

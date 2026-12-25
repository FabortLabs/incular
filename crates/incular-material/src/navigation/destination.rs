//! What the navigation bar, rail and drawer share: a destination that answers
//! presses over all of its area, and the pill behind a selected one.

use std::{rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_core::{Color, Size, Transform as CoreTransform};
use incular_semantics::SemanticAction;
use incular_text::TextStyle;
use incular_widgets::internal::{ActionInteractionController, ActionSurface};
use incular_widgets::{
    Align, Alignment, AnimatedOpacity, BorderRadius, BoxDecoration, Container, DefaultTextStyle,
    IconTheme, IconThemeData, Opacity, Semantics, Stack, Text, Transform, TweenAnimationBuilder,
    Widget,
};

use crate::{ColorScheme, material_theme::helpers::alpha};

/// `NavigationIndicator`'s fade.
const FADE_DURATION: Duration = Duration::from_millis(100);
const DISABLED_OPACITY: f32 = 0.38;

/// Whether a destination is shown as selected and answers presses.
#[derive(Clone, Copy)]
pub(crate) struct DestinationState {
    pub selected: bool,
    pub enabled: bool,
}

impl DestinationState {
    /// `selected` or `unselected`, dimmed while disabled.
    pub(crate) fn color(self, selected: Color, unselected: Color) -> Color {
        match self {
            Self { enabled: false, .. } => alpha(unselected, DISABLED_OPACITY),
            Self { selected: true, .. } => selected,
            Self { .. } => unselected,
        }
    }

    pub(crate) fn icon(self, icon: &Widget, selected: Option<&Widget>, color: Color) -> Widget {
        let icon = selected.filter(|_| self.selected).unwrap_or(icon).clone();
        IconTheme::merge(
            IconThemeData::new().size(24.).color(color),
            DefaultTextStyle::new(TextStyle::new().color(color), icon).merge(),
        )
    }
}

pub(crate) fn destination_label(label: &str, style: &TextStyle, color: Color) -> Widget {
    Text::new(label.to_owned())
        .style(style.clone().color(color))
        .into()
}

/// A label below an icon that opens over `duration` when its destination is
/// selected, moving the icon up from the middle.
pub(crate) fn appearing_label(label: Widget, shown: bool, duration: Duration) -> Widget {
    let shown = if shown { 1. } else { 0. };
    TweenAnimationBuilder::new(shown, duration, |_, progress, child| {
        let progress = Curve::EaseInOutCubicEmphasized.apply(progress);
        let label = child.expect("the label is the tween's child");
        Align::new(Alignment::TOP_CENTER, Opacity::new(progress, label))
            .width_factor(1.)
            .height_factor(progress)
    })
    .child(label)
    .into()
}

/// Flutter's `NavigationIndicator`: a stadium behind the icon of the selected
/// destination, and the ink of a hovered, focused or pressed one.
pub(crate) struct Indicator {
    pub size: Size,
    /// `None` draws no pill.
    pub color: Option<Color>,
    pub duration: Duration,
}

impl Indicator {
    pub(crate) fn behind(
        &self,
        child: Widget,
        state: DestinationState,
        colors: &ColorScheme,
        interaction: &ActionInteractionController,
    ) -> Widget {
        let size = self.size;
        let stadium = move |color| {
            Container::new()
                .width(size.width)
                .height(size.height)
                .decoration(
                    BoxDecoration::new()
                        .color(color)
                        .border_radius(BorderRadius::circular(size.height / 2.)),
                )
        };
        let mut layers = Vec::with_capacity(3);
        if let Some(color) = self.color {
            let grown = if state.selected { 1. } else { 0. };
            let pill = TweenAnimationBuilder::new(grown, self.duration, |_, progress, child| {
                // It widens from 0.4 of its width; its height stays.
                let scale = if progress == 0. {
                    0.
                } else {
                    0.4 + 0.6 * Curve::EaseInOutCubicEmphasized.apply(progress)
                };
                Transform::new(
                    CoreTransform::scale_non_uniform(scale, 1.),
                    child.expect("the pill is the tween's child"),
                )
                .alignment(Alignment::CENTER)
            })
            .child(stadium(color));
            layers.push(AnimatedOpacity::new(grown, FADE_DURATION, pill).into());
        }
        // `_RailDestination`'s ink.
        let (hovered, held) = (alpha(colors.primary, 0.04), alpha(colors.primary, 0.12));
        let interaction = interaction.clone();
        layers.push(Widget::stateful_builder(
            interaction.revision(),
            move |_| {
                let now = interaction.state();
                stadium(if now.pressed || now.focused {
                    held
                } else if now.hovered {
                    hovered
                } else {
                    Color::TRANSPARENT
                })
                .into()
            },
        ));
        layers.push(child);
        Stack::new(layers).alignment(Alignment::CENTER).into()
    }
}

/// A destination that takes presses, focus and semantics over the whole of
/// what `content` builds. The interaction outlives rebuilds, so a press does
/// not end when the selection changes.
pub(crate) fn destination(
    label: String,
    state: DestinationState,
    on_tap: Option<Rc<dyn Fn()>>,
    content: impl Fn(&ActionInteractionController) -> Widget + 'static,
) -> Widget {
    let active = state.enabled && on_tap.is_some();
    let surface =
        Widget::with_mounted_value(ActionInteractionController::new, move |interaction, _| {
            let mut surface = ActionSurface::with_child(content(interaction))
                .color(Color::TRANSPARENT)
                .hover_color(Color::TRANSPARENT)
                .pressed_color(Color::TRANSPARENT)
                .focused_color(Color::TRANSPARENT)
                .disabled_color(Color::TRANSPARENT)
                .interaction_controller(interaction.clone())
                .enabled(state.enabled);
            if let Some(on_tap) = on_tap.clone() {
                surface = surface.on_click_shared(on_tap);
            }
            surface.into()
        });
    let mut semantics = Semantics::new(surface)
        .button(true)
        .selected(state.selected)
        .enabled(state.enabled)
        .label(label);
    if active {
        semantics = semantics.action(SemanticAction::Activate);
    }
    semantics.into()
}

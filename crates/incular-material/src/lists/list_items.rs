use std::rc::Rc;

use crate::ListTileTitleAlignment;
use crate::catalog::theme_of;
use crate::material_theme::{
    ComponentThemeData, ContentComponentThemes, SurfaceComponentThemes,
    helpers::finite_non_negative,
};
use crate::surfaces::{InkSurface, control_ink, theme_ink};
use incular_config::{Alignment, Clip, Constraints, CrossAxisAlignment, EdgeInsets, MainAxisSize};
use incular_controls::ink::{InkShape, InkStyle};
use incular_controls::{Checkbox, ControlTheme, Radio, Switch, current_control_theme};
use incular_core::{Color, TextDirection};
use incular_semantics::{Role as SemanticRole, SemanticAction, SemanticActionKind, SemanticState};
use incular_text::TextStyle;
use incular_widgets::internal::{Expanded, ExplicitSemantics, text_and_icon_theme};
use incular_widgets::{
    Align, BorderRadius, BoxDecoration, Builder, Column, ConstrainedBox, Container,
    DefaultTextStyle, GestureDetector, HitTestBehavior, IconThemeData, OverflowBox, Positioned,
    Row, Semantics, SizedBox, Stack, Text, Widget,
};
use typed_builder::TypedBuilder;

/// Material badge, optionally overlaid on a child.
#[derive(Clone, TypedBuilder)]
pub struct Badge {
    #[builder(setter(into))]
    label: String,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default, setter(strip_option))]
    background_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    foreground_color: Option<Color>,
    #[builder(default, setter(transform = |value: EdgeInsets| Some(value)))]
    padding: Option<EdgeInsets>,
    #[builder(default = true)]
    label_visible: bool,
}

impl Badge {
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            child: None,
            background_color: None,
            foreground_color: None,
            padding: None,
            label_visible: true,
        }
    }

    /// Flutter's `isLabelVisible`: false shows only the child.
    #[must_use]
    pub fn label_visible(mut self, visible: bool) -> Self {
        self.label_visible = visible;
        self
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn foreground_color(mut self, color: Color) -> Self {
        self.foreground_color = Some(color);
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        let on_error = theme.colors.accent_foreground;
        self.build_with_theme(theme, on_error, None, TextDirection::Ltr)
    }

    fn build_with_theme(
        &self,
        theme: &ControlTheme,
        on_error: Color,
        inherited: Option<&ComponentThemeData>,
        direction: TextDirection,
    ) -> Widget {
        if !self.label_visible {
            return self
                .child
                .clone()
                .unwrap_or_else(|| SizedBox::shrink().into());
        }
        let inherited = inherited.cloned().unwrap_or_default();
        let badge: Widget = Container::new()
            .padding(
                self.padding
                    .or(inherited.padding)
                    .unwrap_or_else(|| EdgeInsets::symmetric(4.0, 0.0)),
            )
            .constraints(Constraints::new(
                BADGE_LARGE_SIZE,
                f32::INFINITY,
                BADGE_LARGE_SIZE,
                f32::INFINITY,
            ))
            .decoration(
                BoxDecoration::new()
                    .color(
                        self.background_color
                            .or(inherited.background_color)
                            .or(inherited.color)
                            .unwrap_or(theme.colors.error),
                    )
                    .border_radius(BorderRadius::circular(999.0)),
            )
            .child(
                Align::new(
                    Alignment::CENTER,
                    Text::new(self.label.clone())
                        .style(theme.typography.caption.clone())
                        .color(
                            self.foreground_color
                                .or(inherited.foreground_color)
                                .unwrap_or(on_error),
                        ),
                )
                .width_factor(1.0)
                .height_factor(1.0),
            )
            .into();

        let Some(child) = self.child.clone() else {
            return badge;
        };
        // Flutter's `_RenderBadge`: the label starts `largeSize` before the
        // child's end corner plus an offset of (4, 4), centered on that
        // height, and grows past the child. An empty box at that point holds
        // it, as its size is not known here.
        let label = OverflowBox::new(badge)
            .min_width(0.0)
            .max_width(f32::INFINITY)
            .min_height(0.0)
            .max_height(f32::INFINITY)
            .alignment(Alignment::CENTER_LEFT);
        let label = Positioned::new(label).top(4.0).width(0.0).height(0.0);
        let label = match direction {
            TextDirection::Ltr => label.right(BADGE_LARGE_SIZE - 4.0),
            TextDirection::Rtl => label.left(-4.0),
        };
        Stack::new([child, label.into()])
            .clip_behavior(Clip::None)
            .into()
    }
}

/// `_BadgeDefaultsM3.largeSize`, the least height and width of a label.
const BADGE_LARGE_SIZE: f32 = 16.0;

impl From<Badge> for Widget {
    fn from(value: Badge) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let surfaces = context.depend_on_shared::<SurfaceComponentThemes>();
            value.build_with_theme(
                &current_control_theme(context),
                crate::catalog::theme_of(context)
                    .core()
                    .color_scheme
                    .on_error,
                surfaces.as_ref().map(|themes| &themes.badge_theme),
                context.text_direction().unwrap_or_default(),
            )
        }))
    }
}

/// A Material list tile with optional leading, subtitle, and trailing slots.
#[derive(Clone, TypedBuilder)]
pub struct ListTile {
    #[builder(setter(into))]
    title: Widget,
    #[builder(default, setter(strip_option, into))]
    subtitle: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    leading: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    trailing: Option<Widget>,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default)]
    selected: bool,
    #[builder(default)]
    dense: bool,
    #[builder(default, setter(strip_option))]
    content_padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option))]
    tile_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    selected_tile_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    shape: Option<BorderRadius>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    min_tile_height: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    min_leading_width: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    horizontal_title_gap: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    min_vertical_padding: Option<f32>,
    #[builder(default = ListTileTitleAlignment::TitleHeight)]
    title_alignment: ListTileTitleAlignment,
    #[builder(default)]
    autofocus: bool,
    #[builder(default, setter(strip_option, into))]
    semantic_label: Option<String>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn() + 'static>>
            where
                F: Fn() + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_tap: Option<Rc<dyn Fn() + 'static>>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn() + 'static>>
            where
                F: Fn() + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_long_press: Option<Rc<dyn Fn() + 'static>>,
}

impl ListTile {
    #[must_use]
    pub fn new(title: impl Into<Widget>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            leading: None,
            trailing: None,
            enabled: true,
            selected: false,
            dense: false,
            content_padding: None,
            tile_color: None,
            selected_tile_color: None,
            shape: None,
            min_tile_height: None,
            min_leading_width: None,
            horizontal_title_gap: None,
            min_vertical_padding: None,
            title_alignment: ListTileTitleAlignment::TitleHeight,
            autofocus: false,
            semantic_label: None,
            on_tap: None,
            on_long_press: None,
        }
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

    #[must_use]
    pub fn trailing(mut self, trailing: impl Into<Widget>) -> Self {
        self.trailing = Some(trailing.into());
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[must_use]
    pub fn dense(mut self, dense: bool) -> Self {
        self.dense = dense;
        self
    }

    #[must_use]
    pub fn content_padding(mut self, content_padding: EdgeInsets) -> Self {
        self.content_padding = Some(content_padding);
        self
    }

    #[must_use]
    pub fn tile_color(mut self, color: Color) -> Self {
        self.tile_color = Some(color);
        self
    }

    #[must_use]
    pub fn selected_tile_color(mut self, color: Color) -> Self {
        self.selected_tile_color = Some(color);
        self
    }

    #[must_use]
    pub fn shape(mut self, shape: BorderRadius) -> Self {
        self.shape = Some(shape);
        self
    }

    #[must_use]
    pub fn min_tile_height(mut self, value: f32) -> Self {
        self.min_tile_height = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn min_leading_width(mut self, value: f32) -> Self {
        self.min_leading_width = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn horizontal_title_gap(mut self, value: f32) -> Self {
        self.horizontal_title_gap = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn min_vertical_padding(mut self, value: f32) -> Self {
        self.min_vertical_padding = Some(finite_non_negative(value));
        self
    }

    #[must_use]
    pub fn title_alignment(mut self, value: ListTileTitleAlignment) -> Self {
        self.title_alignment = value;
        self
    }

    /// Requests initial keyboard focus for the enabled tile's existing action.
    #[must_use]
    pub fn autofocus(mut self, value: bool) -> Self {
        self.autofocus = value;
        self
    }

    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_long_press(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_long_press = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        let ink = control_ink(theme);
        self.build_with_theme(theme, None, ink, incular_config::TextDirection::Ltr)
    }

    fn build_with_theme(
        &self,
        theme: &ControlTheme,
        inherited: Option<&ComponentThemeData>,
        mut ink: InkStyle,
        direction: incular_config::TextDirection,
    ) -> Widget {
        let inherited = inherited.cloned().unwrap_or_default();
        let mut padding = self
            .content_padding
            .or(inherited.padding)
            .unwrap_or_else(|| default_tile_padding(direction));
        // `_ListTileDefaultsM3.minVerticalPadding`.
        let min_vertical = self.min_vertical_padding.unwrap_or(8.0);
        padding.top = padding.top.max(min_vertical);
        padding.bottom = padding.bottom.max(min_vertical);
        let row = TileRow {
            leading: self.leading.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            trailing: self.trailing.clone(),
            dense: self.dense,
            padding,
            selected: self.selected,
            enabled: self.enabled,
            min_leading_width: self.min_leading_width,
            horizontal_title_gap: self.horizontal_title_gap,
            title_alignment: self.title_alignment,
        }
        .build(theme);
        let tile_color = if self.selected {
            self.selected_tile_color.unwrap_or(Color::TRANSPARENT)
        } else {
            self.tile_color
                .or(inherited.color)
                .or(inherited.background_color)
                .unwrap_or(Color::TRANSPARENT)
        };
        let mut decoration = BoxDecoration::new().color(tile_color);
        if let Some(shape) = self.shape.or(inherited.shape) {
            decoration = decoration.border_radius(shape);
            ink.shape = InkShape::Contained(shape);
        }
        let default_height = if self.subtitle.is_some() {
            if self.dense { 64.0 } else { 72.0 }
        } else if self.dense {
            48.0
        } else {
            56.0
        };
        let min_height = self
            .min_tile_height
            .or_else(|| inherited.minimum_size.map(|size| size.height))
            .or_else(|| inherited.min_size.map(|size| size.height))
            .unwrap_or(default_height);
        let has_action = self.on_tap.is_some();
        let autofocus = self.autofocus && self.enabled;
        let raw = InkSurface {
            style: ink,
            enabled: self.enabled,
            on_tap: self.on_tap.clone(),
            content: row,
        }
        .build(
            move |row| {
                Container::with_child(row)
                    .decoration(decoration.clone())
                    .constraints(Constraints::new(
                        0.0,
                        f32::INFINITY,
                        min_height,
                        f32::INFINITY,
                    ))
                    .into()
            },
            move |surface| surface.autofocus(autofocus),
        );
        let raw = if let Some(callback) = self.on_long_press.clone() {
            GestureDetector::new(raw)
                .behavior(HitTestBehavior::Opaque)
                .on_long_press(move || callback())
                .into()
        } else {
            raw
        };
        let mut semantics = Semantics::new(raw).button(has_action).enabled(self.enabled);
        if has_action {
            semantics = semantics.action(SemanticAction::Activate);
        }
        let semantic_label = self
            .semantic_label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .or_else(|| self.title.semantic_text());
        match semantic_label {
            Some(label) => semantics.label(label).into(),
            None => semantics.into(),
        }
    }
}

impl From<ListTile> for Widget {
    fn from(value: ListTile) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let content = context.depend_on_shared::<ContentComponentThemes>();
            value.build_with_theme(
                &current_control_theme(context),
                content.as_ref().map(|themes| &themes.list_tile_theme),
                theme_ink(&theme_of(context), BorderRadius::ZERO),
                context.text_direction().unwrap_or_default(),
            )
        }))
    }
}

/// Declares a boolean selection list tile: its fields, builder, setters and
/// widget conversion. Each tile supplies only its own `build`.
macro_rules! toggle_list_tile {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, TypedBuilder)]
        pub struct $name {
            #[builder(setter(into))]
            value: bool,
            #[builder(setter(into))]
            title: Widget,
            #[builder(default, setter(strip_option, into))]
            subtitle: Option<Widget>,
            #[builder(default, setter(strip_option, into))]
            secondary: Option<Widget>,
            #[builder(default = true)]
            enabled: bool,
            #[builder(default)]
            selected: bool,
            #[builder(default)]
            dense: bool,
            #[builder(default, setter(strip_option))]
            content_padding: Option<EdgeInsets>,
            #[builder(default, setter(strip_option, into))]
            semantic_label: Option<String>,
            #[builder(
                default,
                setter(
                    fn transform<F>(callback: F) -> Option<Rc<dyn Fn(bool) + 'static>>
                    where
                        F: Fn(bool) + 'static,
                    {
                        Some(Rc::new(callback))
                    }
                )
            )]
            on_changed: Option<Rc<dyn Fn(bool) + 'static>>,
        }

        impl $name {
            #[must_use]
            pub fn new(value: bool, title: impl Into<Widget>) -> Self {
                Self {
                    value,
                    title: title.into(),
                    subtitle: None,
                    secondary: None,
                    enabled: true,
                    selected: false,
                    dense: false,
                    content_padding: None,
                    semantic_label: None,
                    on_changed: None,
                }
            }

            #[must_use]
            pub fn value(mut self, value: bool) -> Self {
                self.value = value;
                self
            }

            #[must_use]
            pub fn subtitle(mut self, subtitle: impl Into<Widget>) -> Self {
                self.subtitle = Some(subtitle.into());
                self
            }

            #[must_use]
            pub fn secondary(mut self, secondary: impl Into<Widget>) -> Self {
                self.secondary = Some(secondary.into());
                self
            }

            #[must_use]
            pub fn enabled(mut self, enabled: bool) -> Self {
                self.enabled = enabled;
                self
            }

            #[must_use]
            pub fn selected(mut self, selected: bool) -> Self {
                self.selected = selected;
                self
            }

            #[must_use]
            pub fn dense(mut self, dense: bool) -> Self {
                self.dense = dense;
                self
            }

            #[must_use]
            pub fn content_padding(mut self, content_padding: EdgeInsets) -> Self {
                self.content_padding = Some(content_padding);
                self
            }

            #[must_use]
            pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
                self.semantic_label = Some(label.into());
                self
            }

            #[must_use]
            pub fn on_changed(mut self, callback: impl Fn(bool) + 'static) -> Self {
                self.on_changed = Some(Rc::new(callback));
                self
            }

            /// The whole row as one control that says `value`.
            fn surface(&self, role: SemanticRole, row: Widget, style: InkStyle) -> Widget {
                let on_tap = self.on_changed.clone().map(|callback| {
                    let next = !self.value;
                    Rc::new(move || callback(next)) as Rc<dyn Fn()>
                });
                let label = self
                    .semantic_label
                    .clone()
                    .or_else(|| self.title.semantic_text());
                InkSurface {
                    style,
                    enabled: self.enabled,
                    on_tap,
                    content: row,
                }
                .build(|row| row, |surface| surface)
                .semantics(
                    ExplicitSemantics::new(role)
                        .label(label.unwrap_or_default())
                        .state(SemanticState {
                            enabled: self.enabled,
                            has_enabled_state: true,
                            focusable: self.enabled,
                            checked: Some(self.value.into()),
                            ..SemanticState::default()
                        })
                        .actions(if self.enabled && self.on_changed.is_some() {
                            vec![SemanticActionKind::Focus, SemanticActionKind::Activate]
                        } else {
                            Vec::new()
                        }),
                )
            }
        }

        impl From<$name> for Widget {
            fn from(value: $name) -> Self {
                Widget::from(incular_widgets::Builder::new(move |context| {
                    let ink = theme_ink(&theme_of(context), BorderRadius::ZERO);
                    value.build_with_ink(&current_control_theme(context), ink)
                }))
            }
        }
    };
}

toggle_list_tile!(
    /// A full-row checkbox tile.  The controls crate owns the retained checkbox
    /// state and semantic role; this component only composes its visual row.
    CheckboxListTile
);

impl CheckboxListTile {
    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_ink(theme, control_ink(theme))
    }

    fn build_with_ink(&self, theme: &ControlTheme, ink: InkStyle) -> Widget {
        let indicator = Checkbox::new(self.value)
            .enabled(false)
            .build(theme)
            .exclude_semantics();
        let row = TileRow {
            leading: Some(indicator),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            trailing: self.secondary.clone(),
            dense: self.dense,
            padding: selection_tile_padding(self.content_padding, self.dense),
            selected: self.selected,
            enabled: self.enabled,
            min_leading_width: None,
            horizontal_title_gap: None,
            title_alignment: ListTileTitleAlignment::TitleHeight,
        }
        .build(theme);
        self.surface(SemanticRole::Checkbox, row, ink)
    }
}

/// A full-row radio tile.  `selected` is supplied explicitly so the wrapper
/// remains usable with any group state model without introducing a separate
/// selection controller into the Material crate.
#[derive(Clone, TypedBuilder)]
pub struct RadioListTile<T: PartialEq + Clone + 'static> {
    #[builder(setter(into))]
    value: T,
    #[builder(default, setter(strip_option))]
    group_value: Option<T>,
    #[builder(setter(into))]
    title: Widget,
    #[builder(default, setter(strip_option, into))]
    subtitle: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    secondary: Option<Widget>,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default = false)]
    selected: bool,
    #[builder(default)]
    dense: bool,
    #[builder(default, setter(strip_option))]
    content_padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option, into))]
    semantic_label: Option<String>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(T) + 'static>>
            where
                F: Fn(T) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_changed: Option<Rc<dyn Fn(T) + 'static>>,
}

impl<T: PartialEq + Clone + 'static> RadioListTile<T> {
    #[must_use]
    pub fn new(value: T, group_value: Option<T>, title: impl Into<Widget>) -> Self {
        let selected = group_value.as_ref() == Some(&value);
        Self {
            value,
            group_value,
            title: title.into(),
            subtitle: None,
            secondary: None,
            enabled: true,
            selected,
            dense: false,
            content_padding: None,
            semantic_label: None,
            on_changed: None,
        }
    }

    #[must_use]
    pub fn group_value(mut self, group_value: Option<T>) -> Self {
        self.selected = group_value.as_ref() == Some(&self.value);
        self.group_value = group_value;
        self
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Widget>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    #[must_use]
    pub fn secondary(mut self, secondary: impl Into<Widget>) -> Self {
        self.secondary = Some(secondary.into());
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn dense(mut self, dense: bool) -> Self {
        self.dense = dense;
        self
    }

    #[must_use]
    pub fn content_padding(mut self, content_padding: EdgeInsets) -> Self {
        self.content_padding = Some(content_padding);
        self
    }

    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    #[must_use]
    pub fn on_changed(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_changed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_ink(theme, control_ink(theme))
    }

    fn build_with_ink(&self, theme: &ControlTheme, ink: InkStyle) -> Widget {
        let indicator = Radio::new(self.value.clone(), self.group_value.clone())
            .build(theme)
            .exclude_semantics();
        let row = TileRow {
            leading: Some(indicator),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            trailing: self.secondary.clone(),
            dense: self.dense,
            padding: selection_tile_padding(self.content_padding, self.dense),
            selected: self.selected,
            enabled: self.enabled,
            min_leading_width: None,
            horizontal_title_gap: None,
            title_alignment: ListTileTitleAlignment::TitleHeight,
        }
        .build(theme);
        let on_tap = self.on_changed.clone().map(|callback| {
            let value = self.value.clone();
            Rc::new(move || callback(value.clone())) as Rc<dyn Fn()>
        });
        let raw = InkSurface {
            style: ink,
            enabled: self.enabled,
            on_tap,
            content: row,
        }
        .build(|row| row, |surface| surface);
        let has_action = self.enabled && self.on_changed.is_some();
        let mut semantics = Semantics::new(raw).button(has_action).enabled(self.enabled);
        if has_action {
            semantics = semantics.action(SemanticAction::Activate);
        }
        match self.semantic_label.clone() {
            Some(label) => semantics.label(label).into(),
            None => semantics.into(),
        }
    }
}

impl<T: PartialEq + Clone + 'static> From<RadioListTile<T>> for Widget {
    fn from(value: RadioListTile<T>) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let ink = theme_ink(&theme_of(context), BorderRadius::ZERO);
            value.build_with_ink(&current_control_theme(context), ink)
        }))
    }
}

toggle_list_tile!(
    /// A full-row switch tile.  The controls crate's compound switch retains the
    /// checked semantics while this wrapper supplies the Material tile anatomy.
    SwitchListTile
);

impl SwitchListTile {
    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_ink(theme, control_ink(theme))
    }

    fn build_with_ink(&self, theme: &ControlTheme, ink: InkStyle) -> Widget {
        let indicator = Switch::new(self.value)
            .enabled(false)
            .build(theme)
            .exclude_semantics();
        let row = TileRow {
            leading: self.secondary.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            trailing: Some(indicator),
            dense: self.dense,
            padding: selection_tile_padding(self.content_padding, self.dense),
            selected: self.selected,
            enabled: self.enabled,
            min_leading_width: None,
            horizontal_title_gap: None,
            title_alignment: ListTileTitleAlignment::TitleHeight,
        }
        .build(theme);
        self.surface(SemanticRole::Switch, row, ink)
    }
}

/// One list-tile row: leading, title block and trailing slots.
#[derive(Clone)]
struct TileRow {
    leading: Option<Widget>,
    title: Widget,
    subtitle: Option<Widget>,
    trailing: Option<Widget>,
    dense: bool,
    padding: EdgeInsets,
    selected: bool,
    enabled: bool,
    min_leading_width: Option<f32>,
    horizontal_title_gap: Option<f32>,
    title_alignment: ListTileTitleAlignment,
}

/// `_ListTileDefaultsM3.contentPadding`: 16 at the start, 24 at the end.
fn default_tile_padding(direction: incular_config::TextDirection) -> EdgeInsets {
    incular_config::EdgeInsetsDirectional::only(16.0, 0.0, 24.0, 0.0).resolve(direction)
}

/// Default padding of checkbox, radio and switch tiles, which are list
/// tiles in Flutter: the list tile's, with its 8 px minimum vertical
/// padding.
fn selection_tile_padding(content_padding: Option<EdgeInsets>, _dense: bool) -> EdgeInsets {
    let mut padding =
        content_padding.unwrap_or_else(|| default_tile_padding(incular_config::TextDirection::Ltr));
    padding.top = padding.top.max(8.0);
    padding.bottom = padding.bottom.max(8.0);
    padding
}

impl TileRow {
    fn build(self, theme: &ControlTheme) -> Widget {
        // `_ListTileDefaultsM3`: onSurface titles, onSurfaceVariant for the
        // rest, all primary in a selected tile and faded in a disabled one.
        let (title_color, color) = if !self.enabled {
            (
                theme.colors.disabled_foreground,
                theme.colors.disabled_foreground,
            )
        } else if self.selected {
            (theme.colors.accent, theme.colors.accent)
        } else {
            (theme.colors.foreground, theme.colors.foreground_muted)
        };
        let padding = self.padding;
        let background = if self.enabled {
            Color::TRANSPARENT
        } else {
            theme.colors.disabled_surface
        };
        let title_style = TextStyle::new().color(title_color);
        let style = TextStyle::new().color(color);
        let row = Builder::new(move |context| {
            let title = DefaultTextStyle::new(title_style.clone(), self.title.clone())
                .merged_at(context)
                .into();
            text_and_icon_theme(
                DefaultTextStyle::new(style.clone(), self.row(title)).merged_at(context),
                IconThemeData::new().color(color),
            )
        });
        Container::new()
            .padding(padding)
            .color(background)
            .child(row)
            .into()
    }

    /// The tile's slots in a row, with its styled title.
    fn row(&self, title: Widget) -> Widget {
        let TileRow {
            leading,
            subtitle,
            trailing,
            dense,
            min_leading_width,
            horizontal_title_gap,
            title_alignment,
            ..
        } = self.clone();
        let title = if let Some(subtitle) = subtitle {
            Column::new([title, subtitle])
                .main_axis_size(MainAxisSize::Min)
                .alignment(CrossAxisAlignment::Start)
                .spacing(if dense { 2.0 } else { 4.0 })
                .into()
        } else {
            title
        };
        let title_alignment = match title_alignment {
            ListTileTitleAlignment::Top => CrossAxisAlignment::Start,
            ListTileTitleAlignment::Bottom => CrossAxisAlignment::End,
            ListTileTitleAlignment::Center | ListTileTitleAlignment::TitleHeight => {
                CrossAxisAlignment::Center
            }
            // A three-line tile keeps the title block vertically centered in the
            // available tile, matching the Material list's title-height policy.
            ListTileTitleAlignment::ThreeLine => CrossAxisAlignment::Center,
        };
        let title_gap = horizontal_title_gap.unwrap_or(16.0);
        let mut children = Vec::with_capacity(5);
        if let Some(leading) = leading {
            // `_ListTileDefaultsM3.minLeadingWidth`.
            let minimum = min_leading_width.unwrap_or(24.0);
            let leading: Widget = ConstrainedBox::new(
                Constraints::new(minimum, f32::INFINITY, 0.0, f32::INFINITY),
                leading,
            )
            .into();
            children.push(leading);
            children.push(SizedBox::new().width(title_gap).into());
        }
        children.push(Expanded::new(title).into());
        if let Some(trailing) = trailing {
            children.push(SizedBox::new().width(title_gap).into());
            children.push(trailing);
        }
        Row::new(children)
            .main_axis_size(MainAxisSize::Max)
            .alignment(title_alignment)
            .into()
    }
}

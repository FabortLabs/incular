//! Material text, selection, autocomplete, and form-field descriptors.

use super::input::{InputDecoration, InputDecorationThemeData, InputDecorator};
use crate::{IconAndInputThemes, TextInputAction, TextInputType};
use incular_config::TextDirection;
use incular_controls::{ControlTheme, TextFieldStyle, current_control_theme};
use incular_core::{Color, Size};
use incular_text::{TextAlign, TextEditingValue, TextSelection, TextStyle};
use incular_widgets::internal::{SelectionAreaController, TextEditingController, observe_taps};
use incular_widgets::{
    AbsorbPointer, AutovalidateMode, Border, BorderRadius, BoxDecoration, Container,
    DefaultSelectionStyle, Directionality, EditableText as RawEditableText, FocusNode, Form,
    FormField, Semantics, Text, TextInputActionHint, TextInputFormatter, TextInputTypeHint, Widget,
};
use std::rc::Rc;
use typed_builder::TypedBuilder;

type Validator = Rc<dyn Fn(&str) -> Option<String>>;
type ChangedCallback = Rc<dyn Fn(&str)>;

fn text_input_type_hint(input_type: TextInputType) -> TextInputTypeHint {
    match input_type {
        TextInputType::Text
        | TextInputType::Datetime
        | TextInputType::Name
        | TextInputType::StreetAddress
        | TextInputType::None => TextInputTypeHint::Text,
        TextInputType::Multiline => TextInputTypeHint::Multiline,
        TextInputType::Number { signed, decimal } => TextInputTypeHint::Number { signed, decimal },
        TextInputType::Phone => TextInputTypeHint::Phone,
        TextInputType::EmailAddress => TextInputTypeHint::Email,
        TextInputType::Url => TextInputTypeHint::Url,
        TextInputType::VisiblePassword => TextInputTypeHint::Password,
    }
}

fn text_input_action_hint(action: TextInputAction, multiline: bool) -> TextInputActionHint {
    match action {
        // Keep the styled field's line-based fallback independent of the
        // raw editor's keyboard-based automatic action.
        TextInputAction::Unspecified if multiline => TextInputActionHint::Newline,
        TextInputAction::Unspecified => TextInputActionHint::Done,
        TextInputAction::None => TextInputActionHint::None,
        TextInputAction::Done
        | TextInputAction::Continue
        | TextInputAction::Join
        | TextInputAction::EmergencyCall => TextInputActionHint::Done,
        TextInputAction::Go | TextInputAction::Route => TextInputActionHint::Go,
        TextInputAction::Search => TextInputActionHint::Search,
        TextInputAction::Send => TextInputActionHint::Send,
        TextInputAction::Next => TextInputActionHint::Next,
        TextInputAction::Previous => TextInputActionHint::Previous,
        TextInputAction::Newline => TextInputActionHint::Newline,
    }
}
/// Read-only text with Material selection behavior.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
pub struct SelectableText {
    #[builder(setter(into))]
    text: String,
    #[builder(default)]
    style: TextStyle,
    #[builder(default = incular_text::TextAlign::Start)]
    align: incular_text::TextAlign,
}

impl SelectableText {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self::builder().text(text).build()
    }

    #[must_use]
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    #[must_use]
    pub fn color(mut self, color: incular_core::Color) -> Self {
        self.style = self.style.color(color);
        self
    }

    #[must_use]
    pub fn align(mut self, align: incular_text::TextAlign) -> Self {
        self.align = align;
        self
    }
}

impl From<SelectableText> for Widget {
    fn from(value: SelectableText) -> Self {
        Widget::selectable_text_styled(value.text, value.style, value.align)
    }
}

/// Material selection area coordinating selectable descendants.
#[derive(Clone)]
pub struct SelectionArea {
    controller: SelectionAreaController,
    child: Widget,
    context_menu_builder: Option<incular_widgets::EditableTextContextMenuBuilder>,
}

impl std::fmt::Debug for SelectionArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectionArea")
            .field("controller", &self.controller)
            .field("child", &self.child)
            .field("context_menu", &self.context_menu_builder.is_some())
            .finish()
    }
}

impl PartialEq for SelectionArea {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && self.child == other.child
            && match (&self.context_menu_builder, &other.context_menu_builder) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl SelectionArea {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::with_controller(SelectionAreaController::new(), child)
    }

    #[must_use]
    pub fn with_controller(controller: SelectionAreaController, child: impl Into<Widget>) -> Self {
        Self {
            controller,
            child: child.into(),
            context_menu_builder: Some(super::default_text_context_menu_builder()),
        }
    }

    #[must_use]
    pub fn controller(&self) -> SelectionAreaController {
        self.controller.clone()
    }

    /// Observes the selected content (Flutter's
    /// `SelectionArea.onSelectionChanged`). The callback runs when the
    /// selected text changes, with the new content, or with `None` once
    /// nothing is selected. It is stored on the controller, so setting it on
    /// a rebuilt area replaces the previous callback.
    #[must_use]
    pub fn on_selection_changed(
        self,
        callback: impl Fn(Option<incular_widgets::SelectedContent>) + 'static,
    ) -> Self {
        self.controller.set_selection_changed_listener(callback);
        self
    }

    /// Builds the menu a secondary click opens (Flutter's
    /// `SelectionArea.contextMenuBuilder`). Defaults to the platform's
    /// [`AdaptiveTextSelectionToolbar`](super::AdaptiveTextSelectionToolbar).
    #[must_use]
    pub fn context_menu_builder(
        mut self,
        builder: impl for<'a> Fn(
            &incular_widgets::BuildContext<'a>,
            &incular_widgets::TextContextMenu,
        ) -> Widget
        + 'static,
    ) -> Self {
        self.context_menu_builder = Some(Rc::new(builder));
        self
    }

    /// Replaces the context menu builder; `None` disables the menu.
    #[must_use]
    pub fn context_menu_builder_rc(
        mut self,
        builder: Option<incular_widgets::EditableTextContextMenuBuilder>,
    ) -> Self {
        self.context_menu_builder = builder;
        self
    }
}

impl From<SelectionArea> for Widget {
    fn from(value: SelectionArea) -> Self {
        match value.context_menu_builder {
            Some(builder) => {
                Widget::selection_area_with_context_menu(value.controller, value.child, builder)
            }
            None => Widget::selection_area(value.controller, value.child),
        }
    }
}

/// Material autocomplete model. Presentation is composed from ordinary
/// Material popup/list controls, matching Flutter's builder-oriented API.
pub struct Autocomplete<T> {
    options: Vec<T>,
    label: Rc<dyn Fn(&T) -> String>,
    query: String,
    selected: Option<usize>,
}

impl<T> Autocomplete<T> {
    #[must_use]
    pub fn new(
        options: impl IntoIterator<Item = T>,
        label: impl Fn(&T) -> String + 'static,
    ) -> Self {
        Self {
            options: options.into_iter().collect(),
            label: Rc::new(label),
            query: String::new(),
            selected: None,
        }
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected = None;
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub fn matching_indices(&self) -> Vec<usize> {
        let needle = self.query.to_lowercase();
        self.options
            .iter()
            .enumerate()
            .filter_map(|(index, option)| {
                ((self.label)(option).to_lowercase().contains(&needle)).then_some(index)
            })
            .collect()
    }

    #[must_use]
    pub fn option(&self, index: usize) -> Option<&T> {
        self.options.get(index)
    }

    #[must_use]
    pub fn select(&mut self, index: usize) -> Option<&T> {
        self.options.get(index)?;
        self.selected = Some(index);
        self.options.get(index)
    }

    #[must_use]
    pub fn selected(&self) -> Option<&T> {
        self.selected.and_then(|index| self.options.get(index))
    }
}

impl Autocomplete<String> {
    #[must_use]
    pub fn strings(options: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::new(options.into_iter().map(Into::into), |value| value.clone())
    }
}

/// Material text input.
///
/// Flutter's Material `TextField` is the themed wrapper around the core
/// `widgets/EditableText` primitive.  The same split is kept here: the
/// controller, caret, selection, and IME state remain in the core widget while
/// this descriptor owns Material chrome and the Material text-style API.
#[derive(Clone)]
pub struct TextField {
    controller: TextEditingController,
    size: Size,
    placeholder: String,
    decoration: TextFieldStyle,
    material_decoration: Option<InputDecoration>,
    style: TextStyle,
    on_submit: Option<Rc<dyn Fn(String) + 'static>>,
    on_editing_complete: Option<Rc<dyn Fn() + 'static>>,
    on_changed: Option<ChangedCallback>,
    enabled: bool,
    read_only: bool,
    obscure_text: bool,
    autofocus: bool,
    max_length: Option<usize>,
    min_lines: Option<usize>,
    max_lines: Option<usize>,
    expands: bool,
    text_align: TextAlign,
    text_direction: Option<TextDirection>,
    cursor_color: Option<incular_core::Color>,
    selection_color: Option<incular_core::Color>,
    cursor_width: Option<f32>,
    cursor_height: Option<f32>,
    cursor_radius: Option<f32>,
    show_cursor: Option<bool>,
    keyboard_type: TextInputType,
    text_input_action: TextInputAction,
    input_formatters: Vec<Rc<dyn TextInputFormatter>>,
    focus_node: Option<FocusNode>,
    can_request_focus: bool,
    semantic_label: Option<String>,
    helper_text: Option<String>,
    error_text: Option<String>,
    on_tap: Option<Rc<dyn Fn() + 'static>>,
    context_menu_builder: Option<incular_widgets::EditableTextContextMenuBuilder>,
    selection_handles_builder: Option<incular_widgets::TextSelectionHandlesBuilder>,
}

impl TextField {
    #[must_use]
    pub fn new(controller: TextEditingController) -> Self {
        Self {
            controller,
            size: Size::ZERO,
            placeholder: String::new(),
            decoration: TextFieldStyle::default(),
            material_decoration: None,
            style: TextStyle::default(),
            on_submit: None,
            on_editing_complete: None,
            on_changed: None,
            enabled: true,
            read_only: false,
            obscure_text: false,
            autofocus: false,
            max_length: None,
            min_lines: None,
            max_lines: Some(1),
            expands: false,
            text_align: TextAlign::Start,
            text_direction: None,
            cursor_color: None,
            selection_color: None,
            cursor_width: None,
            cursor_height: None,
            cursor_radius: None,
            show_cursor: None,
            keyboard_type: TextInputType::Text,
            text_input_action: TextInputAction::Unspecified,
            input_formatters: Vec::new(),
            // Keep a retained node even when callers do not provide one.  It
            // gives the Material decorator a real focus source for focused
            // borders and keeps ordinary fields keyboard-addressable without
            // requiring an explicit FocusNode in every application.
            focus_node: None,
            can_request_focus: true,
            semantic_label: None,
            helper_text: None,
            error_text: None,
            on_tap: None,
            context_menu_builder: Some(super::default_text_context_menu_builder()),
            selection_handles_builder: Some(super::default_text_selection_handles_builder()),
        }
    }

    /// Creates an editor with an internally-owned controller.  Use
    /// [`TextField::new`] when the application needs controller ownership.
    #[must_use]
    pub fn uncontrolled() -> Self {
        Self::new(TextEditingController::new())
    }

    /// Explicit constructor spelling for controller-owned fields.
    #[must_use]
    pub fn with_controller(controller: TextEditingController) -> Self {
        Self::new(controller)
    }

    /// Replaces the retained controller while preserving the descriptor's
    /// Material configuration.
    #[must_use]
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = controller;
        self
    }

    /// Sets the logical size. A zero component keeps the natural size on that
    /// axis, matching the core `EditableText` primitive.
    #[must_use]
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Sets Material decoration (surface, border, radius, and padding).
    #[must_use]
    pub fn decoration(mut self, decoration: impl Into<TextFieldStyle>) -> Self {
        self.decoration = decoration.into();
        self
    }

    /// Sets Flutter-shaped decoration while retaining the lower-level style
    /// conversion used by the existing renderer-neutral controls.
    #[must_use]
    pub fn input_decoration(mut self, decoration: InputDecoration) -> Self {
        if self.placeholder.is_empty()
            && let Some(hint) = decoration.hint_text.clone()
        {
            self.placeholder = hint;
        }
        self.semantic_label = decoration.label_text.clone();
        self.helper_text = decoration.helper_text.clone();
        self.error_text = decoration.error_text.clone();
        self.decoration = decoration.clone().into();
        self.material_decoration = Some(decoration);
        self
    }

    /// Sets the text style used by the editable content.
    #[must_use]
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets the maximum number of lines. Values greater than one enable
    /// multiline editing; `None` means an unbounded multiline editor.
    #[must_use]
    pub fn max_lines(mut self, max_lines: impl Into<Option<usize>>) -> Self {
        self.max_lines = max_lines.into().map(|lines| lines.max(1));
        self
    }

    /// Convenience for a multiline Material text field. Flutter represents a
    /// text area with `TextField(maxLines: ...)`, rather than a separate
    /// `TextArea` widget.
    #[must_use]
    pub fn multiline(self, multiline: bool) -> Self {
        self.max_lines(if multiline { None } else { Some(1) })
    }

    #[must_use]
    pub fn on_submit(mut self, on_submit: impl Fn(String) + 'static) -> Self {
        self.on_submit = Some(Rc::new(on_submit));
        self
    }

    #[must_use]
    pub fn on_editing_complete(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_editing_complete = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(&str) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    /// Builds the menu a secondary click opens (Flutter's
    /// `TextField.contextMenuBuilder`). Defaults to the platform's
    /// [`AdaptiveTextSelectionToolbar`](super::AdaptiveTextSelectionToolbar).
    #[must_use]
    pub fn context_menu_builder(
        mut self,
        builder: impl for<'a> Fn(
            &incular_widgets::BuildContext<'a>,
            &incular_widgets::TextContextMenu,
        ) -> Widget
        + 'static,
    ) -> Self {
        self.context_menu_builder = Some(Rc::new(builder));
        self
    }

    /// Replaces the context menu builder; `None` disables the menu, like
    /// Flutter's `contextMenuBuilder: null`.
    #[must_use]
    pub fn context_menu_builder_rc(
        mut self,
        builder: Option<incular_widgets::EditableTextContextMenuBuilder>,
    ) -> Self {
        self.context_menu_builder = builder;
        self
    }

    /// Replaces the touch selection handles builder; `None` removes the
    /// handles. Flutter `TextSelectionControls.buildHandle` is the builder.
    #[must_use]
    pub fn selection_handles_builder_rc(
        mut self,
        builder: Option<incular_widgets::TextSelectionHandlesBuilder>,
    ) -> Self {
        self.selection_handles_builder = builder;
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    #[must_use]
    pub fn obscure_text(mut self, obscure: bool) -> Self {
        self.obscure_text = obscure;
        self
    }
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }
    #[must_use]
    pub fn max_length(mut self, max_length: impl Into<Option<usize>>) -> Self {
        self.max_length = max_length.into();
        self
    }

    #[must_use]
    pub fn min_lines(mut self, lines: Option<usize>) -> Self {
        self.min_lines = lines.map(|value| value.max(1));
        self
    }

    #[must_use]
    pub fn expands(mut self, value: bool) -> Self {
        self.expands = value;
        self
    }

    #[must_use]
    pub fn text_align(mut self, value: TextAlign) -> Self {
        self.text_align = value;
        self
    }

    #[must_use]
    pub fn text_direction(mut self, value: TextDirection) -> Self {
        self.text_direction = Some(value);
        self
    }

    #[must_use]
    pub fn cursor_color(mut self, value: incular_core::Color) -> Self {
        self.cursor_color = Some(value);
        self
    }

    #[must_use]
    pub fn selection_color(mut self, value: incular_core::Color) -> Self {
        self.selection_color = Some(value);
        self
    }

    #[must_use]
    pub fn cursor_width(mut self, value: f32) -> Self {
        self.cursor_width = Some(value.max(0.0));
        self
    }

    #[must_use]
    pub fn cursor_height(mut self, value: Option<f32>) -> Self {
        self.cursor_height = value.map(|height| height.max(0.0));
        self
    }

    #[must_use]
    pub fn cursor_radius(mut self, value: f32) -> Self {
        self.cursor_radius = Some(value.max(0.0));
        self
    }

    #[must_use]
    pub fn show_cursor(mut self, value: bool) -> Self {
        self.show_cursor = Some(value);
        self
    }

    #[must_use]
    pub fn keyboard_type(mut self, value: TextInputType) -> Self {
        self.keyboard_type = value;
        self
    }

    #[must_use]
    pub fn text_input_action(mut self, value: TextInputAction) -> Self {
        self.text_input_action = value;
        self
    }

    #[must_use]
    pub fn input_formatter(mut self, value: impl TextInputFormatter + 'static) -> Self {
        self.input_formatters.push(Rc::new(value));
        self
    }

    #[must_use]
    pub fn input_formatters(
        mut self,
        values: impl IntoIterator<Item = Rc<dyn TextInputFormatter>>,
    ) -> Self {
        self.input_formatters.extend(values);
        self
    }

    /// Updates the controller's selection without taking ownership of the
    /// core editing algorithm.
    #[must_use]
    pub fn selection(self, value: TextSelection) -> Self {
        self.controller.set_selection(value);
        self
    }

    #[must_use]
    pub fn text_editing_value(self, value: TextEditingValue) -> Self {
        self.controller.set_value(value);
        self
    }

    #[must_use]
    pub fn helper_text(mut self, value: impl Into<String>) -> Self {
        self.helper_text = Some(value.into());
        self
    }

    #[must_use]
    pub fn error_text(mut self, value: impl Into<String>) -> Self {
        self.error_text = Some(value.into());
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn focus_node(mut self, value: FocusNode) -> Self {
        self.focus_node = Some(value);
        self
    }

    #[must_use]
    pub fn can_request_focus(mut self, value: bool) -> Self {
        self.can_request_focus = value;
        self
    }

    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    fn build(
        &self,
        context: &incular_widgets::BuildContext<'_>,
        theme: &ControlTheme,
        focus_node: &FocusNode,
    ) -> Widget {
        let background = self.decoration.background.unwrap_or(theme.colors.surface);
        let foreground = self.decoration.foreground.unwrap_or({
            if self.style.has_explicit_color {
                self.style.color
            } else {
                theme.colors.foreground
            }
        });
        let radius = self.decoration.border_radius.unwrap_or(theme.input.radius);
        let padding = self
            .decoration
            .padding
            .unwrap_or_else(|| theme.density.padding());
        let border = self
            .decoration
            .border
            .unwrap_or_else(|| Border::new(theme.input.border_width, theme.colors.border));
        let multiline = self.max_lines.is_none_or(|lines| lines != 1);

        // The editor has no inset of its own (Flutter's `EditableText`).
        // The plain field keeps its 8 px text inset and 32 px minimum
        // height; a decorator's content padding already insets the text.
        let text_inset = if self.material_decoration.is_some() {
            incular_config::EdgeInsets::symmetric(0., 8.)
        } else {
            incular_config::EdgeInsets::all(8.)
        };
        let mut raw = RawEditableText::new(self.controller.clone())
            .center_single_line_vertically(true)
            .platform_tap_selection(true)
            .size(self.size)
            .content_padding(text_inset)
            .multiline(multiline)
            .min_lines(self.min_lines)
            .max_lines(self.max_lines)
            .expands(self.expands)
            .text_align(self.text_align)
            .enabled(self.enabled)
            .read_only(self.read_only)
            .obscure_text(self.obscure_text)
            .cursor_width(self.cursor_width.unwrap_or(1.0))
            .cursor_height(self.cursor_height)
            .cursor_radius(self.cursor_radius.unwrap_or(0.0))
            .show_cursor(self.show_cursor.unwrap_or(true))
            .cursor_color(self.cursor_color.unwrap_or(Color::WHITE))
            .selection_color(
                self.selection_color
                    .unwrap_or(Color::rgba(72, 120, 220, 150)),
            )
            .placeholder(self.placeholder.clone())
            .style(self.style.clone().color(foreground))
            .input_type(text_input_type_hint(self.keyboard_type))
            .input_action(text_input_action_hint(self.text_input_action, multiline))
            .autofocus(self.autofocus)
            .context_menu_builder_rc(self.context_menu_builder.clone())
            .selection_handles_builder_rc(self.selection_handles_builder.clone());
        // The editor is the field's one focus target; a `Focus` around it would
        // be a second Tab stop.
        raw = raw.focus_node(focus_node.clone());
        if self.on_submit.is_some() || self.on_editing_complete.is_some() {
            let on_submit = self.on_submit.clone();
            let on_editing_complete = self.on_editing_complete.clone();
            raw = raw.on_submit(move |value| {
                if let Some(callback) = &on_submit {
                    callback(value);
                }
                if let Some(callback) = &on_editing_complete {
                    callback();
                }
            });
        }

        let formatters = self.input_formatters.clone();
        let limit = self.max_length;
        let transform = if formatters.is_empty() && limit.is_none() {
            None
        } else {
            Some(Rc::new(
                move |old: &incular_text::TextEditingValue,
                      current: &incular_text::TextEditingValue| {
                    let mut next = current.clone();
                    for formatter in &formatters {
                        next = formatter.format_edit_update(old, &next);
                    }
                    if let Some(limit) = limit {
                        next = incular_widgets::LengthLimitingTextInputFormatter::new(limit)
                            .format_edit_update(old, &next);
                    }
                    next
                },
            )
                as Rc<
                    dyn Fn(
                        &incular_text::TextEditingValue,
                        &incular_text::TextEditingValue,
                    ) -> incular_text::TextEditingValue,
                >)
        };
        let mut editor = Widget::from(incular_widgets::ConstrainedBox::new(
            incular_config::Constraints::new(0., f32::INFINITY, 32., f32::INFINITY),
            raw.edit_callbacks(transform, self.on_changed.clone()),
        ));
        if let Some(callback) = self.on_tap.clone() {
            editor = observe_taps(editor, callback);
        }
        // A disabled or read-only Material field must not mutate its retained
        // controller from pointer input.  Keyboard/IME policy remains in the
        // platform editor bridge, while this wrapper enforces the public
        // interaction contract immediately.
        if !self.enabled || self.read_only {
            editor = AbsorbPointer::new(editor).absorbing(true).into();
        }

        let mut content: Widget = if let Some(decoration) = &self.material_decoration {
            let decoration_theme = context
                .depend_on::<InputDecorationThemeData>()
                .or_else(|| {
                    context
                        .depend_on_shared::<IconAndInputThemes>()
                        .map(|themes| themes.input_decoration_theme.clone())
                })
                .unwrap_or_default();
            let mut decoration = decoration.apply_defaults(&decoration_theme);
            if decoration.error_text.is_none() {
                decoration.error_text = self.error_text.clone();
            }
            // `_InputDecoratorDefaultsM3`: 12 px text, onSurfaceVariant or
            // for errors the error color.
            let small = |color| Some(TextStyle::new().font_size(12.).color(color));
            let muted = theme.colors.foreground_muted;
            decoration.label_style = decoration.label_style.or_else(|| small(muted));
            decoration.helper_style = decoration.helper_style.or_else(|| small(muted));
            decoration.counter_style = decoration.counter_style.or_else(|| small(muted));
            decoration.error_style = decoration.error_style.or_else(|| small(theme.colors.error));
            InputDecorator::new(decoration, editor)
                .focused(focus_node.has_focus())
                .empty(self.controller.with_value(|value| value.text.is_empty()))
                .enabled(self.enabled)
                .into()
        } else {
            Container::new()
                .padding(padding)
                .decoration(
                    BoxDecoration::new()
                        .color(background)
                        .border(border)
                        .border_radius(BorderRadius::circular(radius)),
                )
                .child(editor)
                .into()
        };
        // InputDecorator owns Material labels and helper/error rows.  The
        // outer compatibility label is only needed for the renderer-neutral
        // TextFieldStyle path; adding it here as well duplicates labels.
        if self.material_decoration.is_none()
            && (self.label_text().is_some()
                || self.helper_text.is_some()
                || self.error_text.is_some())
        {
            let mut children = Vec::with_capacity(4);
            if let Some(label) = self.label_text() {
                children.push(Widget::from(Text::new(label)));
            }
            children.push(content);
            if let Some(helper) = self.helper_text.clone().or_else(|| self.error_text.clone()) {
                children.push(Widget::from(Text::new(helper)));
            }
            content = incular_widgets::Column::new(children).spacing(4.0).into();
        }
        if let Some(direction) = self.text_direction {
            content = Directionality::new(direction, content).into();
        }
        if self.cursor_color.is_some() || self.selection_color.is_some() {
            let mut selection = DefaultSelectionStyle::new(content);
            if let Some(color) = self.cursor_color {
                selection = selection.cursor_color(color);
            }
            if let Some(color) = self.selection_color {
                selection = selection.selection_color(color);
            }
            content = selection.into();
        }
        focus_node.set_can_request_focus(self.can_request_focus);
        // The editor itself says what it is, holds and can do, except that a
        // tap starts editing and that the field takes focus.
        let label = self.semantic_label.as_ref().unwrap_or(&self.placeholder);
        let editable = self.enabled && !self.read_only;
        if self.enabled || !label.is_empty() {
            let mut semantics = Semantics::new(content);
            if !label.is_empty() {
                semantics = semantics.label(label.clone());
            }
            if self.enabled {
                let node = focus_node.clone();
                semantics = semantics.on_focus(move || {
                    node.request_focus();
                });
            }
            if editable {
                let (text, node) = (self.controller.clone(), focus_node.clone());
                semantics = semantics.on_tap(move || {
                    text.collapse_unset_selection();
                    node.request_focus();
                });
            }
            content = semantics.into();
        }
        content
    }

    fn label_text(&self) -> Option<&str> {
        self.semantic_label.as_deref()
    }
}

impl Default for TextField {
    fn default() -> Self {
        Self::uncontrolled()
    }
}

impl From<TextField> for Widget {
    fn from(value: TextField) -> Self {
        let value = Rc::new(value);
        // A field without a node of the application keeps its own for as long as
        // it is mounted, so a parent that rebuilds it does not take its focus.
        Widget::with_mounted_value(FocusNode::new, move |own_node, context| {
            let theme = current_control_theme(context);
            let node = value.focus_node.as_ref().unwrap_or(own_node);
            value.build(context, &theme, node)
        })
    }
}

/// Material form field convenience wrapper around [`TextField`]. Validation
/// remains owned by the core `Form`/`FormField` model; the callbacks are kept
/// on the descriptor so applications can attach them while composing a form.
#[derive(Clone)]
pub struct TextFormField {
    controller: TextEditingController,
    validator: Option<Validator>,
    on_saved: Option<Rc<dyn Fn(String)>>,
    on_submit: Option<Rc<dyn Fn(String)>>,
    on_editing_complete: Option<Rc<dyn Fn()>>,
    on_changed: Option<ChangedCallback>,
    on_tap: Option<Rc<dyn Fn()>>,
    autovalidate_mode: AutovalidateMode,
    placeholder: String,
    style: Option<TextStyle>,
    decoration: Option<TextFieldStyle>,
    input_decoration: Option<InputDecoration>,
    size: Size,
    max_lines: Option<usize>,
    min_lines: Option<usize>,
    expands: bool,
    text_align: TextAlign,
    text_direction: Option<TextDirection>,
    cursor_color: Option<incular_core::Color>,
    selection_color: Option<incular_core::Color>,
    cursor_width: Option<f32>,
    cursor_height: Option<f32>,
    cursor_radius: Option<f32>,
    show_cursor: Option<bool>,
    keyboard_type: TextInputType,
    text_input_action: TextInputAction,
    input_formatters: Vec<Rc<dyn TextInputFormatter>>,
    focus_node: Option<FocusNode>,
    can_request_focus: bool,
    enabled: bool,
    read_only: bool,
    obscure_text: bool,
    autofocus: bool,
    max_length: Option<usize>,
}

impl Default for TextFormField {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFormField {
    #[must_use]
    pub fn new() -> Self {
        Self {
            controller: TextEditingController::new(),
            validator: None,
            on_saved: None,
            on_submit: None,
            on_editing_complete: None,
            on_changed: None,
            on_tap: None,
            autovalidate_mode: AutovalidateMode::Disabled,
            placeholder: String::new(),
            style: None,
            decoration: None,
            input_decoration: None,
            size: Size::new(200.0, 36.0),
            max_lines: Some(1),
            min_lines: None,
            expands: false,
            text_align: TextAlign::Start,
            text_direction: None,
            cursor_color: None,
            selection_color: None,
            cursor_width: None,
            cursor_height: None,
            cursor_radius: None,
            show_cursor: None,
            keyboard_type: TextInputType::Text,
            text_input_action: TextInputAction::Unspecified,
            input_formatters: Vec::new(),
            focus_node: None,
            can_request_focus: true,
            enabled: true,
            read_only: false,
            obscure_text: false,
            autofocus: false,
            max_length: None,
        }
    }

    #[must_use]
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = controller;
        self
    }

    #[must_use]
    pub fn with_controller(self, controller: TextEditingController) -> Self {
        self.controller(controller)
    }

    #[must_use]
    pub fn validator(mut self, validator: impl Fn(&str) -> Option<String> + 'static) -> Self {
        self.validator = Some(Rc::new(validator));
        self
    }

    /// Registers the callback used by an enclosing [`Form`] when its save
    /// operation succeeds.  Call [`Self::register_with_form`] with the same
    /// descriptor to connect this callback to the retained form registry.
    #[must_use]
    pub fn on_saved(mut self, callback: impl Fn(String) + 'static) -> Self {
        self.on_saved = Some(Rc::new(callback));
        self
    }

    /// Connects this field's controller, validator, autovalidation policy, and
    /// save callback to an explicit core form controller.  This is the
    /// Rust-native equivalent of Flutter's implicit `Form.of(context)` lookup
    /// and keeps registration independent of widget rebuilds.
    #[must_use]
    pub fn register_with_form(&self, form: &Form) -> FormField {
        let controller = self.controller.clone();
        let mut field = form.register(controller);
        if let Some(validator) = self.validator.clone() {
            field = field.validator(move |text| validator(text));
        }
        if self.autovalidate_mode != AutovalidateMode::Disabled {
            field = field.autovalidate(self.autovalidate_mode);
        }
        if let Some(callback) = self.on_saved.clone() {
            field = field.on_saved(move |text| callback(text));
        }
        field
    }

    #[must_use]
    pub fn on_submit(mut self, on_submit: impl Fn(String) + 'static) -> Self {
        self.on_submit = Some(Rc::new(on_submit));
        self
    }

    #[must_use]
    pub fn on_editing_complete(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_editing_complete = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(&str) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = mode;
        self
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    #[must_use]
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    #[must_use]
    pub fn decoration(mut self, decoration: impl Into<TextFieldStyle>) -> Self {
        self.decoration = Some(decoration.into());
        self
    }

    #[must_use]
    pub fn input_decoration(mut self, decoration: InputDecoration) -> Self {
        self.input_decoration = Some(decoration);
        self
    }

    #[must_use]
    pub fn size(mut self, size: incular_core::Size) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn max_lines(mut self, max_lines: impl Into<Option<usize>>) -> Self {
        self.max_lines = max_lines.into().map(|lines| lines.max(1));
        self
    }

    #[must_use]
    pub fn min_lines(mut self, lines: Option<usize>) -> Self {
        self.min_lines = lines.map(|value| value.max(1));
        self
    }

    #[must_use]
    pub fn expands(mut self, value: bool) -> Self {
        self.expands = value;
        self
    }

    #[must_use]
    pub fn text_align(mut self, value: TextAlign) -> Self {
        self.text_align = value;
        self
    }

    #[must_use]
    pub fn text_direction(mut self, value: TextDirection) -> Self {
        self.text_direction = Some(value);
        self
    }

    #[must_use]
    pub fn cursor_color(mut self, value: incular_core::Color) -> Self {
        self.cursor_color = Some(value);
        self
    }

    #[must_use]
    pub fn selection_color(mut self, value: incular_core::Color) -> Self {
        self.selection_color = Some(value);
        self
    }

    #[must_use]
    pub fn cursor_width(mut self, value: f32) -> Self {
        self.cursor_width = Some(value.max(0.0));
        self
    }

    #[must_use]
    pub fn cursor_height(mut self, value: Option<f32>) -> Self {
        self.cursor_height = value.map(|height| height.max(0.0));
        self
    }

    #[must_use]
    pub fn cursor_radius(mut self, value: f32) -> Self {
        self.cursor_radius = Some(value.max(0.0));
        self
    }

    #[must_use]
    pub fn show_cursor(mut self, value: bool) -> Self {
        self.show_cursor = Some(value);
        self
    }

    #[must_use]
    pub fn keyboard_type(mut self, value: TextInputType) -> Self {
        self.keyboard_type = value;
        self
    }

    #[must_use]
    pub fn text_input_action(mut self, value: TextInputAction) -> Self {
        self.text_input_action = value;
        self
    }

    #[must_use]
    pub fn input_formatter(mut self, value: impl TextInputFormatter + 'static) -> Self {
        self.input_formatters.push(Rc::new(value));
        self
    }

    #[must_use]
    pub fn input_formatters(
        mut self,
        values: impl IntoIterator<Item = Rc<dyn TextInputFormatter>>,
    ) -> Self {
        self.input_formatters.extend(values);
        self
    }

    #[must_use]
    pub fn focus_node(mut self, value: FocusNode) -> Self {
        self.focus_node = Some(value);
        self
    }

    #[must_use]
    pub fn can_request_focus(mut self, value: bool) -> Self {
        self.can_request_focus = value;
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    #[must_use]
    pub fn obscure_text(mut self, obscure_text: bool) -> Self {
        self.obscure_text = obscure_text;
        self
    }

    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    #[must_use]
    pub fn max_length(mut self, max_length: impl Into<Option<usize>>) -> Self {
        self.max_length = max_length.into();
        self
    }
}

impl From<TextFormField> for Widget {
    fn from(value: TextFormField) -> Self {
        let controller = value.controller;
        let validation_error = if matches!(
            value.autovalidate_mode,
            AutovalidateMode::Always | AutovalidateMode::OnUserInteraction
        ) {
            value
                .validator
                .as_ref()
                .and_then(|validator| validator(&controller.text()))
        } else {
            None
        };
        let mut field = TextField::new(controller)
            .placeholder(value.placeholder)
            .size(value.size)
            .max_lines(value.max_lines)
            .min_lines(value.min_lines)
            .expands(value.expands)
            .text_align(value.text_align)
            .autofocus(value.autofocus)
            .keyboard_type(value.keyboard_type)
            .text_input_action(value.text_input_action)
            .can_request_focus(value.can_request_focus);
        if let Some(width) = value.cursor_width {
            field = field.cursor_width(width);
        }
        if let Some(height) = value.cursor_height {
            field = field.cursor_height(Some(height));
        }
        if let Some(radius) = value.cursor_radius {
            field = field.cursor_radius(radius);
        }
        if let Some(show_cursor) = value.show_cursor {
            field = field.show_cursor(show_cursor);
        }
        field = field.input_formatters(value.input_formatters);
        if let Some(direction) = value.text_direction {
            field = field.text_direction(direction);
        }
        if let Some(color) = value.cursor_color {
            field = field.cursor_color(color);
        }
        if let Some(color) = value.selection_color {
            field = field.selection_color(color);
        }
        if let Some(node) = value.focus_node {
            field = field.focus_node(node);
        }
        if let Some(style) = value.style {
            field = field.style(style);
        }
        if let Some(decoration) = value.input_decoration {
            let decoration = match validation_error {
                Some(error) => decoration.error(error),
                None => decoration,
            };
            field = field.input_decoration(decoration);
        } else if let Some(decoration) = value.decoration {
            field = field.decoration(decoration);
        }
        if let Some(on_submit) = value.on_submit {
            field = field.on_submit(move |text| on_submit(text));
        }
        if let Some(on_editing_complete) = value.on_editing_complete {
            field = field.on_editing_complete(move || on_editing_complete());
        }
        if let Some(on_changed) = value.on_changed {
            field = field.on_changed(move |text| on_changed(text));
        }
        if let Some(on_tap) = value.on_tap {
            field = field.on_tap(move || on_tap());
        }
        field = field
            .enabled(value.enabled)
            .read_only(value.read_only)
            .obscure_text(value.obscure_text)
            .max_length(value.max_length);
        field.into()
    }
}

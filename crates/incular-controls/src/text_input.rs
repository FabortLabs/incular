use crate::styles::TextFieldStyle;
use crate::theme::ControlTheme;
use incular_config::EdgeInsets;
use incular_core::Size;
use incular_widgets::internal::TextEditingController;
use incular_widgets::{
    Border, BorderRadius, BoxDecoration, BuildContext, Container, EditableText as RawEditableText,
    FieldBinding, FocusNode, Semantics, TextFieldBinding, Widget,
};
use std::rc::Rc;
use typed_builder::TypedBuilder;

/// Space between a field's editor bounds and its text.
const FIELD_TEXT_INSET: f32 = 8.;
/// The editor's minimum height inside a field.
const FIELD_MIN_HEIGHT: f32 = 32.;

/// How the editor lays out its text. Set only by [`TextArea`] and
/// [`DocumentEditor`]; a single-line field never uses paragraph layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum EditorLayout {
    #[default]
    SingleLine,
    Multiline,
    Paragraphs,
}

/// Base UI terminology for a single-line text control. `TextField` remains
/// the descriptive compatibility name used by existing applications.
pub type Input = TextField;

/// Styled single-line text input field.
#[derive(Clone, TypedBuilder)]
pub struct TextField {
    #[builder(default = TextEditingController::new(), setter(into))]
    controller: TextEditingController,
    #[builder(default = Size::ZERO)]
    size: Size,
    #[builder(default = String::new(), setter(into))]
    placeholder: String,
    #[builder(default)]
    style: TextFieldStyle,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default)]
    read_only: bool,
    #[builder(default, setter(strip_option))]
    focus_node: Option<FocusNode>,
    #[builder(default)]
    autofocus: bool,
    #[builder(default)]
    obscure_text: bool,
    #[builder(default, setter(skip))]
    binding: Option<FieldBinding>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(String) + 'static>>
            where
                F: Fn(String) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_submit: Option<Rc<dyn Fn(String) + 'static>>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(String) + 'static>>
            where
                F: Fn(String) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_changed: Option<Rc<dyn Fn(String) + 'static>>,
    #[builder(default, setter(skip))]
    layout: EditorLayout,
    #[builder(
        default = Some(crate::text_context_menu::default_text_context_menu_builder()),
        setter(skip)
    )]
    context_menu_builder: Option<incular_widgets::EditableTextContextMenuBuilder>,
}

impl Default for TextField {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl TextField {
    /// Builds the menu a secondary click opens. Defaults to the Controls
    /// [`text_context_menu`](crate::text_context_menu::text_context_menu).
    #[must_use]
    pub fn context_menu_builder(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, &incular_widgets::TextContextMenu) -> Widget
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

    #[must_use]
    pub fn new(controller: TextEditingController) -> Self {
        Self::builder().controller(controller).build()
    }

    /// Edits a field of a typed form: `TextField::bind(&form.email)`. The
    /// border marks an error; [`field::Root`](crate::field::Root) around it
    /// shows the text.
    #[must_use]
    pub fn bind(field: impl Into<TextFieldBinding>) -> Self {
        let field = field.into();
        let mut input =
            Self::new(field.controller().clone()).focus_node(field.field().focus_node().clone());
        input.binding = Some(field.field().clone());
        input
    }

    /// Sets an explicit logical size. A zero component keeps the natural
    /// intrinsic size for that axis.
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

    #[must_use]
    pub fn style(mut self, style: TextFieldStyle) -> Self {
        self.style = style;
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

    /// The node that holds this field's focus, to move focus to it or to
    /// follow it from outside. The field makes its own by default.
    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Focuses the field when it first appears, unless something else in
    /// its scope has focus already.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Shows dots instead of the text, for a password.
    #[must_use]
    pub fn obscure_text(mut self, obscure: bool) -> Self {
        self.obscure_text = obscure;
        self
    }

    #[must_use]
    pub fn on_submit(mut self, on_submit: impl Fn(String) + 'static) -> Self {
        self.on_submit = Some(Rc::new(on_submit));
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_form(theme, None, None)
    }

    fn build_with_context(&self, context: &BuildContext<'_>, theme: &ControlTheme) -> Widget {
        self.build_with_form(
            theme,
            context.depend_on::<crate::form::FormScope>(),
            context.depend_on::<crate::field::FieldScope>(),
        )
    }

    fn build_with_form(
        &self,
        theme: &ControlTheme,
        form: Option<crate::form::FormScope>,
        field: Option<crate::field::FieldScope>,
    ) -> Widget {
        let multiline = self.layout != EditorLayout::SingleLine;
        let bg = self.style.background.unwrap_or(theme.colors.surface);
        let fg = self.style.foreground.unwrap_or(theme.colors.foreground);
        let radius = self.style.border_radius.unwrap_or(theme.input.radius);
        let padding = self.style.padding.unwrap_or_else(|| {
            if multiline {
                EdgeInsets::all(8.0)
            } else {
                theme.density.padding()
            }
        });
        let error = self.binding.as_ref().and_then(FieldBinding::error_text);
        let border = self.style.border.unwrap_or_else(|| {
            let color = if error.is_some() {
                theme.colors.error
            } else {
                theme.colors.border
            };
            Border::new(theme.input.border_width, color)
        });
        let placeholder_color = self
            .style
            .placeholder_color
            .unwrap_or(theme.colors.foreground_muted);

        let effective_enabled = self.enabled
            && !form.as_ref().is_some_and(|scope| scope.disabled())
            && !field.as_ref().is_some_and(|field| field.disabled);
        // The editor has no inset of its own (Flutter's `EditableText`);
        // the field keeps its 8 px text inset and 32 px minimum height.
        let mut raw = RawEditableText::new(self.controller.clone())
            .center_single_line_vertically(true)
            .platform_tap_selection(true)
            .selection_color(crate::EDITOR_SELECTION_COLOR)
            .cursor_color(fg)
            .size(self.size)
            .content_padding(EdgeInsets::all(FIELD_TEXT_INSET))
            .multiline(multiline)
            .placeholder(self.placeholder.clone())
            .placeholder_color(placeholder_color)
            .style(theme.typography.body.clone().color(fg))
            .enabled(effective_enabled)
            .read_only(self.read_only)
            .autofocus(self.autofocus)
            .obscure_text(self.obscure_text)
            .paragraph_layout(self.layout == EditorLayout::Paragraphs)
            .context_menu_builder_rc(self.context_menu_builder.clone());
        if let Some(node) = &self.focus_node {
            raw = raw.focus_node(node.clone());
        }
        if let Some(focused) = self.style.border_focused {
            // The outline belongs to the field's outer rounded box, not the
            // inner text area: grow it past the editor by the padding and
            // the resting border the box adds around it, and give it the
            // box's radius. `Border` paints inside its rectangle, so it
            // covers the resting border exactly.
            raw = raw
                .focused_border(focused, radius)
                .focused_border_outset(padding + border.dimensions());
        }

        // Enter inserts a line break in a text area, so it never submits.
        if !multiline && (self.on_submit.is_some() || form.is_some()) {
            let callback = self.on_submit.clone();
            raw = raw.on_submit(move |value| {
                if let Some(callback) = callback.as_ref() {
                    callback(value);
                }
                if let Some(form) = form.as_ref() {
                    let _ = form.submit();
                }
            });
        }

        if let Some(callback) = self.on_changed.clone() {
            raw = raw.on_changed(move |text: &str| callback(text.to_owned()));
        }
        let raw = match (field, error) {
            (Some(field), _) => field.describe(raw),
            (None, Some(error)) => Semantics::new(raw).hint(error).invalid(true).into(),
            (None, None) => raw.into(),
        };
        let editor: Widget = incular_widgets::ConstrainedBox::new(
            incular_config::Constraints::new(0., f32::INFINITY, FIELD_MIN_HEIGHT, f32::INFINITY),
            raw,
        )
        .into();

        Container::new()
            .padding(padding)
            .decoration(
                BoxDecoration::new()
                    .color(bg)
                    .border(border)
                    .border_radius(BorderRadius::circular(radius)),
            )
            .child(editor)
            .into()
    }
}

impl From<TextField> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TextField) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let theme = crate::theme::current_control_theme(context);
            value.build_with_context(context, &theme)
        }))
    }
}

/// Styled multiline text editing area.
#[derive(Clone, Default, TypedBuilder)]
pub struct TextArea {
    #[builder(default = TextEditingController::new(), setter(into))]
    controller: TextEditingController,
    #[builder(default = Size::ZERO)]
    size: Size,
    #[builder(default = String::new(), setter(into))]
    placeholder: String,
    #[builder(default)]
    style: TextFieldStyle,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default)]
    read_only: bool,
    #[builder(default, setter(strip_option))]
    focus_node: Option<FocusNode>,
    #[builder(default)]
    autofocus: bool,
    #[builder(default, setter(skip))]
    binding: Option<FieldBinding>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(String) + 'static>>
            where
                F: Fn(String) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_changed: Option<Rc<dyn Fn(String) + 'static>>,
}

impl TextArea {
    #[must_use]
    pub fn new(controller: TextEditingController) -> Self {
        Self::builder().controller(controller).build()
    }

    /// Edits a field of a typed form, as
    /// [`TextField::bind`] does.
    #[must_use]
    pub fn bind(field: impl Into<TextFieldBinding>) -> Self {
        let field = field.into();
        let mut input =
            Self::new(field.controller().clone()).focus_node(field.field().focus_node().clone());
        input.binding = Some(field.field().clone());
        input
    }

    /// Sets an explicit logical size. A zero component keeps the natural
    /// intrinsic size for that axis.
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

    #[must_use]
    pub fn style(mut self, style: TextFieldStyle) -> Self {
        self.style = style;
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

    /// The node that holds this field's focus, to move focus to it or to
    /// follow it from outside. The field makes its own by default.
    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Focuses the field when it first appears, unless something else in
    /// its scope has focus already.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_form(theme, None, None)
    }

    fn build_with_context(&self, context: &BuildContext<'_>, theme: &ControlTheme) -> Widget {
        self.build_with_form(
            theme,
            context.depend_on::<crate::form::FormScope>(),
            context.depend_on::<crate::field::FieldScope>(),
        )
    }

    fn build_with_form(
        &self,
        theme: &ControlTheme,
        form: Option<crate::form::FormScope>,
        field: Option<crate::field::FieldScope>,
    ) -> Widget {
        TextField {
            controller: self.controller.clone(),
            size: self.size,
            placeholder: self.placeholder.clone(),
            style: self.style.clone(),
            enabled: self.enabled,
            read_only: self.read_only,
            focus_node: self.focus_node.clone(),
            autofocus: self.autofocus,
            obscure_text: false,
            binding: self.binding.clone(),
            on_submit: None,
            on_changed: self.on_changed.clone(),
            layout: EditorLayout::Multiline,
            context_menu_builder: Some(
                crate::text_context_menu::default_text_context_menu_builder(),
            ),
        }
        .build_with_form(theme, form, field)
    }
}

impl From<TextArea> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TextArea) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let theme = crate::theme::current_control_theme(context);
            value.build_with_context(context, &theme)
        }))
    }
}

/// Styled multiline editor for long documents, such as source files or logs.
///
/// It looks and behaves like [`TextArea`], but lays out its text one line
/// (hard-broken paragraph) at a time through
/// [`EditableText::paragraph_layout`](incular_widgets::EditableText::paragraph_layout):
/// an edit lays out only the lines it changes, so typing near the top of a
/// file of thousands of lines costs about as much as typing at its end, and
/// only the lines in view are painted. [`TextArea`] keeps Flutter's
/// whole-text layout, which suits short text.
#[derive(Clone, Default, TypedBuilder)]
pub struct DocumentEditor {
    #[builder(default = TextEditingController::new(), setter(into))]
    controller: TextEditingController,
    #[builder(default = Size::ZERO)]
    size: Size,
    #[builder(default = String::new(), setter(into))]
    placeholder: String,
    #[builder(default)]
    style: TextFieldStyle,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default)]
    read_only: bool,
    #[builder(default, setter(strip_option))]
    focus_node: Option<FocusNode>,
    #[builder(default)]
    autofocus: bool,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(String) + 'static>>
            where
                F: Fn(String) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_changed: Option<Rc<dyn Fn(String) + 'static>>,
}

impl DocumentEditor {
    #[must_use]
    pub fn new(controller: TextEditingController) -> Self {
        Self::builder().controller(controller).build()
    }

    /// Sets an explicit logical size. A zero component keeps the natural
    /// intrinsic size for that axis.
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

    #[must_use]
    pub fn style(mut self, style: TextFieldStyle) -> Self {
        self.style = style;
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

    /// The node that holds this field's focus, to move focus to it or to
    /// follow it from outside. The field makes its own by default.
    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Focuses the field when it first appears, unless something else in
    /// its scope has focus already.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_with_form(theme, None, None)
    }

    fn build_with_context(&self, context: &BuildContext<'_>, theme: &ControlTheme) -> Widget {
        self.build_with_form(
            theme,
            context.depend_on::<crate::form::FormScope>(),
            context.depend_on::<crate::field::FieldScope>(),
        )
    }

    fn build_with_form(
        &self,
        theme: &ControlTheme,
        form: Option<crate::form::FormScope>,
        field: Option<crate::field::FieldScope>,
    ) -> Widget {
        TextField {
            controller: self.controller.clone(),
            size: self.size,
            placeholder: self.placeholder.clone(),
            style: self.style.clone(),
            enabled: self.enabled,
            read_only: self.read_only,
            focus_node: self.focus_node.clone(),
            autofocus: self.autofocus,
            obscure_text: false,
            binding: None,
            on_submit: None,
            on_changed: self.on_changed.clone(),
            layout: EditorLayout::Paragraphs,
            context_menu_builder: Some(
                crate::text_context_menu::default_text_context_menu_builder(),
            ),
        }
        .build_with_form(theme, form, field)
    }
}

impl From<DocumentEditor> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DocumentEditor) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let theme = crate::theme::current_control_theme(context);
            value.build_with_context(context, &theme)
        }))
    }
}

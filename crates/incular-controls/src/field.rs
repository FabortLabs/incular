//! Accessible form-field anatomy. The root is intentionally visual-neutral;
//! labels, descriptions, and errors compose with any input control.

use incular_config::CrossAxisAlignment;
use incular_core::Color;
use incular_semantics::{Role as SemanticRole, SemanticState};
use incular_widgets::internal::ExplicitSemantics;
use incular_widgets::{
    AbsorbPointer, Column, ExcludeFocus, ExcludeSemantics, FieldBinding, Focus, FocusNode,
    Semantics, Text, TextFieldBinding, Widget,
};
use std::rc::Rc;
use typed_builder::TypedBuilder;

/// What a screen reader says about the control of a [`Root`] when it gets
/// focus. A text field reads this from its environment.
#[derive(Clone)]
pub(crate) struct FieldScope {
    label: Option<String>,
    /// The description, then the error.
    hint: String,
    invalid: bool,
    required: bool,
    pub(crate) disabled: bool,
}

impl FieldScope {
    pub(crate) fn describe(&self, control: impl Into<Widget>) -> Widget {
        let mut semantics = Semantics::new(control);
        if let Some(label) = &self.label {
            semantics = semantics.label(label.clone());
        }
        if !self.hint.is_empty() {
            semantics = semantics.hint(self.hint.clone());
        }
        if self.required {
            semantics = semantics.required(true);
        }
        semantics.invalid(self.invalid).into()
    }
}

#[derive(Clone, Default, TypedBuilder)]
pub struct Root {
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
    #[builder(default, setter(strip_option, into))]
    description: Option<String>,
    #[builder(default, setter(strip_option, into))]
    error: Option<String>,
    #[builder(default = false)]
    disabled: bool,
    #[builder(default = false)]
    required: bool,
    #[builder(default, setter(strip_option))]
    invalid: Option<bool>,
    #[builder(default, setter(skip))]
    binding: Option<FieldBinding>,
    /// Goes around the child.
    #[builder(default, setter(skip))]
    focus_node: Option<FocusNode>,
    /// The child is a text field, which reads [`FieldScope`].
    #[builder(default, setter(skip))]
    describes_child: bool,
}
impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A labelled text field for a field of a typed form, with its error:
    /// `field::Root::text("Email", &form.email)`. Use [`Root::bind_error`]
    /// with [`TextField::bind`](crate::text_input::TextField::bind) to
    /// configure the text field too.
    #[must_use]
    pub fn text(label: impl Into<String>, field: impl Into<TextFieldBinding>) -> Self {
        let field = field.into();
        let error = field.field().clone();
        let mut root = Self::new()
            .label(label)
            .child(crate::text_input::TextField::bind(field))
            .bind_error(error);
        root.describes_child = true;
        root
    }

    /// Connects the child to a field of a typed form: shows the field's error,
    /// focuses the child when a form moves focus to the field, and tells the
    /// form when focus leaves it. For a child that takes the field's focus
    /// node itself, use [`Root::bind_error`].
    #[must_use]
    pub fn bind(self, field: impl Into<FieldBinding>) -> Self {
        let field = field.into();
        let node = field.focus_node().clone();
        let mut root = self.bind_error(field);
        root.focus_node = Some(node);
        root
    }

    /// Shows the error of a field of a typed form. Only this widget rebuilds
    /// when it changes.
    #[must_use]
    pub fn bind_error(mut self, field: impl Into<FieldBinding>) -> Self {
        self.binding = Some(field.into());
        self
    }
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self.describes_child = false;
        self
    }
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    #[must_use]
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self.invalid = Some(true);
        self
    }
    #[must_use]
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }
    #[must_use]
    pub fn invalid(mut self, value: bool) -> Self {
        self.invalid = Some(value);
        self
    }
    #[must_use]
    pub fn required(mut self, value: bool) -> Self {
        self.required = value;
        self
    }
    #[must_use]
    pub fn is_invalid(&self) -> bool {
        self.invalid.unwrap_or_else(|| self.error.is_some())
    }
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    #[must_use]
    pub fn build(&self) -> Widget {
        self.build_with(false, None)
    }

    /// The error of the bound field, or the one that was set.
    fn error_text(&self) -> Option<String> {
        let bound = self.binding.as_ref().and_then(FieldBinding::error_text);
        bound.or_else(|| self.error.clone())
    }

    fn build_with(&self, inherited_disabled: bool, error_color: Option<Color>) -> Widget {
        let error = self.error_text();
        let has_bound_error = self.error.is_none() && error.is_some();
        let invalid = has_bound_error || self.is_invalid();
        let hint = [self.description.as_deref(), error.as_deref()];
        let hint: Vec<_> = hint.into_iter().flatten().collect();
        let disabled = self.disabled || inherited_disabled;
        let scope = FieldScope {
            label: self.label.clone(),
            hint: hint.join(". "),
            invalid,
            required: self.required,
            disabled,
        };
        // The control says its label and description itself.
        let is_described = self.describes_child || self.focus_node.is_some();
        let text = |text: String| -> Widget {
            ExcludeSemantics::new(Text::new(text))
                .excluding(is_described)
                .into()
        };
        let mut children = Vec::new();
        if let Some(label) = &self.label {
            children.push(text(label.clone()));
        }
        if let Some(child) = &self.child {
            let child = match &self.focus_node {
                Some(node) => Focus::new(scope.describe(child.clone()))
                    .node(node.clone())
                    .can_request_focus(false)
                    .skip_traversal(true)
                    .into(),
                None => child.clone(),
            };
            children.push(Widget::environment_scope(scope.clone(), child));
        }
        if let Some(description) = &self.description {
            children.push(text(description.clone()));
        }
        if let Some(error) = error {
            let mut text = Text::new(error);
            if let Some(color) = error_color {
                text = text.color(color);
            }
            // An error may come long after the edit, from a server.
            let error = Semantics::new(text)
                .live_region(true)
                .container(is_described);
            children.push(error.into());
        }
        // Form fields are block-level controls: labels and validation text
        // align with the leading edge while the input may expand to the
        // available width.  Column's generic default is centered, which made
        // a full-width field look detached from its label in desktop layouts.
        let mut visual: Widget = Column::new(children)
            .spacing(4.)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .into();
        if disabled {
            visual = ExcludeFocus::new(AbsorbPointer::new(visual)).into();
        }
        if is_described {
            return visual;
        }
        visual.semantics(
            ExplicitSemantics::new(SemanticRole::GenericContainer)
                .label(self.label.clone().unwrap_or_default())
                .description(scope.hint)
                .state(SemanticState {
                    enabled: !disabled,
                    invalid,
                    required: self.required,
                    ..SemanticState::default()
                }),
        )
    }
}
impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let inherited_disabled = context
                .depend_on::<crate::fieldset::FieldsetScope>()
                .is_some_and(|scope| scope.disabled);
            let error_color = Some(crate::theme::current_control_theme(context).colors.error);
            value.build_with(inherited_disabled, error_color)
        }))
    }
}

#[derive(Clone, TypedBuilder)]
pub struct Label {
    #[builder(setter(into))]
    child: Widget,
}
impl Label {
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self::builder()
            .child(incular_widgets::Text::new(label))
            .build()
    }
    #[must_use]
    pub fn child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}
impl From<Label> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Label) -> Self {
        value.child
    }
}

#[derive(Clone, TypedBuilder)]
pub struct Description {
    #[builder(setter(into))]
    child: Widget,
}

#[derive(Clone, TypedBuilder)]
pub struct Control {
    #[builder(setter(into))]
    child: Widget,
}
impl Control {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}
impl From<Control> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Control) -> Self {
        value.child
    }
}
impl Description {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self::builder()
            .child(incular_widgets::Text::new(text))
            .build()
    }
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}
impl From<Description> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Description) -> Self {
        value.child
    }
}

#[derive(Clone, TypedBuilder)]
pub struct Error {
    #[builder(setter(into))]
    child: Widget,
}
impl Error {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self::builder()
            .child(incular_widgets::Text::new(text))
            .build()
    }
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}
impl From<Error> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Error) -> Self {
        value.child
    }
}

/// Small validation state handle useful when a form updates without replacing
/// its entire widget descriptor.
#[derive(Clone, Default)]
pub struct ValidationState {
    invalid: Rc<std::cell::Cell<bool>>,
}
impl ValidationState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn invalid(&self) -> bool {
        self.invalid.get()
    }
    pub fn set_invalid(&self, value: bool) {
        self.invalid.set(value);
    }
}

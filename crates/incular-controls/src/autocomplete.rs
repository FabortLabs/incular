//! Free-form completion surface sharing Select/Combobox list parts.

use crate::ControlTheme;
pub use crate::popup::{Arrow, Popup, Portal, Positioner, Trigger};
pub use crate::select::{Item, List};
use incular_widgets::internal::TextEditingController;
use incular_widgets::{EditableText, Opacity, Positioned, Stack, Widget};
use std::rc::Rc;
use typed_builder::TypedBuilder;

#[derive(Clone, TypedBuilder)]
pub struct Root {
    #[builder(default = String::new(), setter(into))]
    query: String,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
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
    on_query_change: Option<Rc<dyn Fn(String) + 'static>>,
}

impl Default for Root {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn query(mut self, value: impl Into<String>) -> Self {
        self.query = value.into();
        self
    }

    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }

    #[must_use]
    pub fn on_query_change(mut self, callback: impl Fn(String) + 'static) -> Self {
        self.on_query_change = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn build(&self, _theme: &ControlTheme) -> Widget {
        editable_query_surface(
            self.query.clone(),
            self.child.clone(),
            self.on_query_change.clone(),
        )
    }
}

pub(crate) fn editable_query_surface(
    query: String,
    visual: Option<Widget>,
    on_query_change: Option<Rc<dyn Fn(String) + 'static>>,
) -> Widget {
    let controller = TextEditingController::with_text(query);
    let mut editor =
        EditableText::new(controller)
            .center_single_line_vertically(true)
            .selection_color(crate::EDITOR_SELECTION_COLOR);
    if let Some(callback) = on_query_change {
        editor = editor.on_changed(move |text: &str| callback(text.to_owned()));
    }
    let editor: Widget = editor.into();
    match visual {
        None => editor,
        Some(visual) => {
            // The invisible editor keeps its semantics: since Opacity follows
            // Flutter (a zero alpha drops semantics unless
            // `alwaysIncludeSemantics`, rendering/proxy_box.dart
            // `RenderOpacity.visitChildrenForSemantics`), opt back in.
            Stack::new([
                visual,
                Positioned::fill(Opacity::new(0.0, editor).always_include_semantics(true)).into(),
            ])
            .into()
        }
    }
}

impl From<Root> for Widget {
    fn from(value: Root) -> Self {
        let value = Rc::new(value);
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(&crate::theme::current_control_theme(context))
        }))
    }
}

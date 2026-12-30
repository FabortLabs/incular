//! Menu, context-menu, and menubar parts. All navigation consumers can share
//! `CompositeController` from this crate.
//!
//! Put the [`Item`]s of an open menu in a [`Popup`], so that assistive
//! technology reads them as one menu. In a [`Portal`]'s overlay the arrow keys
//! move between them.

pub use crate::popup::{
    Arrow, Close, Description, Portal, Positioner, Root as PopupRoot, Title, Trigger,
};
use crate::theme::current_control_theme;
use incular_semantics::{Role as SemanticRole, SemanticActionKind, SemanticState};
use incular_widgets::internal::{ActionSurface, ExplicitSemantics};
use incular_widgets::{BuildContext, Semantics, Widget};
use std::rc::Rc;
use typed_builder::TypedBuilder;

/// Holds the parts of a menu. It adds no role: its trigger is not in the menu,
/// so [`Popup`] carries that.
#[derive(Clone, Default, TypedBuilder)]
pub struct Root {
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default = false)]
    modal: bool,
}

impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Not used yet: the popup parts have no modal state, so the page behind
    /// an open menu stays reachable.
    #[must_use]
    pub fn modal(mut self, value: bool) -> Self {
        self.modal = value;
        self
    }

    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }
}
impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        value
            .child
            .unwrap_or_else(|| incular_widgets::SizedBox::shrink().into())
    }
}

/// The surface that holds the items of an open menu, with the menu role.
#[derive(Clone, TypedBuilder)]
pub struct Popup {
    #[builder(setter(into))]
    child: Widget,
}

impl Popup {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}
impl From<Popup> for Widget {
    fn from(value: Popup) -> Self {
        Semantics::new(value.child).role(SemanticRole::Menu).into()
    }
}

/// One command in a menu, named by the text in its child.
///
/// A click, Enter or Space presses it. It paints only the theme's hover and
/// pressed fills and its focus ring; the look is the child's. The child keeps
/// its own size and is centered when the item is larger, as in a button, so a
/// row that should start at the edge has to fill the width.
#[derive(Clone, TypedBuilder)]
pub struct Item {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default = false)]
    disabled: bool,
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
    on_press: Option<Rc<dyn Fn() + 'static>>,
}

impl Item {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }

    /// A disabled item cannot be pressed, takes no keyboard focus and is
    /// announced as unavailable.
    #[must_use]
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    /// Runs when the item is chosen. The menu stays open until the app closes
    /// it, for example from this callback.
    #[must_use]
    pub fn on_press(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(callback));
        self
    }
}
impl From<Item> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Item) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            item_with_context(context, &value)
        }))
    }
}

fn item_with_context(context: &BuildContext<'_>, item: &Item) -> Widget {
    let theme = current_control_theme(context);
    let enabled = !item.disabled;
    let mut surface = ActionSurface::with_child(item.child.clone())
        .hover_color(theme.colors.hover_overlay)
        .pressed_color(theme.colors.pressed_overlay)
        .focused_color(theme.colors.focus_ring)
        .enabled(enabled);
    let mut actions = Vec::new();
    if enabled {
        actions.push(SemanticActionKind::Focus);
        if let Some(on_press) = &item.on_press {
            surface = surface.on_click_shared(Rc::clone(on_press));
            actions.push(SemanticActionKind::Activate);
        }
    }
    Widget::from(surface).semantics(
        ExplicitSemantics::new(SemanticRole::MenuItem)
            .state(SemanticState {
                enabled,
                focusable: enabled,
                ..SemanticState::default()
            })
            .actions(actions),
    )
}

/// A visual divider between items. It adds no role, so a purely visual child
/// is skipped by assistive technology.
#[derive(Clone, Default, TypedBuilder)]
pub struct Separator {
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Separator {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }
}

impl From<Separator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Separator) -> Self {
        value
            .child
            .unwrap_or_else(|| incular_widgets::SizedBox::shrink().into())
    }
}

/// Related items, exposed as one group.
#[derive(Clone, TypedBuilder)]
pub struct Group {
    #[builder(setter(into))]
    child: Widget,
}

impl Group {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }
}

impl From<Group> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Group) -> Self {
        Semantics::new(value.child).role(SemanticRole::Group).into()
    }
}
pub type ContextMenu = Root;
pub type Menubar = Root;

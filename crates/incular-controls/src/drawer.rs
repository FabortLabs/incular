//! Native drawer surface built on the retained stack/interaction primitives.

use crate::direction::text_direction;
use crate::modal::{close, dialog, in_place};
use crate::overlay::Side;
use crate::theme::{ControlTheme, current_control_theme};
use incular_config::{EdgeInsets, TextDirection};
use incular_core::Color;
use incular_semantics::Role;
use incular_widgets::{
    BorderRadius, BoxDecoration, Builder, Container, ModalBarrier, Positioned, SizedBox, Stack,
    StackFit, Widget,
};
use std::rc::Rc;
use typed_builder::TypedBuilder;

#[derive(Clone, TypedBuilder)]
pub struct Root {
    #[builder(default = false)]
    open: bool,
    /// The edge that the panel opens from. Defaults to [`Side::End`].
    #[builder(default = Side::End)]
    side: Side,
    #[builder(default = 320., setter(transform = |value: f32| value.max(1.)))]
    width: f32,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
    #[builder(default, setter(strip_option, into))]
    panel: Option<Widget>,
    #[builder(default = true)]
    modal: bool,
    /// Padding inside the panel. Defaults to 16 on every side.
    #[builder(default = EdgeInsets::all(16.))]
    panel_padding: EdgeInsets,
    /// The panel's corner radii. Defaults to 6 on every corner.
    #[builder(default = BorderRadius::circular(6.))]
    panel_radius: BorderRadius,
    #[builder(default, setter(skip))]
    on_open_change: Option<Rc<dyn Fn(bool) + 'static>>,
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
    pub fn open(mut self, value: bool) -> Self {
        self.open = value;
        self
    }

    #[must_use]
    pub fn default_open(self, value: bool) -> Self {
        self.open(value)
    }

    #[must_use]
    pub fn side(mut self, value: Side) -> Self {
        self.side = value;
        self
    }

    #[must_use]
    pub fn panel_padding(mut self, value: EdgeInsets) -> Self {
        self.panel_padding = value;
        self
    }

    #[must_use]
    pub fn panel_radius(mut self, value: BorderRadius) -> Self {
        self.panel_radius = value;
        self
    }

    #[must_use]
    pub fn width(mut self, value: f32) -> Self {
        self.width = value.max(1.);
        self
    }

    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }

    #[must_use]
    pub fn panel(mut self, value: impl Into<Widget>) -> Self {
        self.panel = Some(value.into());
        self
    }

    #[must_use]
    pub fn modal(mut self, value: bool) -> Self {
        self.modal = value;
        self
    }

    /// What a screen reader calls it, such as its title.
    #[must_use]
    pub fn label(mut self, value: impl Into<String>) -> Self {
        self.label = Some(value.into());
        self
    }

    #[must_use]
    pub fn on_open_change(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(callback));
        self
    }
}

/// Flutter's `Colors.black54`, the scrim behind an open `Drawer`.
const BARRIER: Color = Color::rgba(0, 0, 0, 138);

impl Root {
    fn build(&self, theme: &ControlTheme, direction: TextDirection) -> Widget {
        // Without a page, as in a scaffold's drawer slot, an open drawer
        // covers the area it is given.
        let base = self.child.clone().unwrap_or_else(|| {
            if self.open {
                SizedBox::square(f32::INFINITY).into()
            } else {
                SizedBox::shrink().into()
            }
        });
        // The page is the first child of the same stack whether the drawer is
        // open or not, so opening it neither rebuilds nor resizes the page.
        let mut children = vec![base];
        if self.open {
            if self.modal {
                let barrier = ModalBarrier::new()
                    .color(BARRIER)
                    .dismissible(self.on_open_change.is_some())
                    .on_dismiss(close(self.on_open_change.clone()));
                children.push(Positioned::fill(barrier).into());
            }
            let panel: Widget = Container::new()
                .width(self.width)
                .padding(self.panel_padding)
                .decoration(
                    BoxDecoration::new()
                        .color(theme.colors.surface_elevated)
                        .border_radius(self.panel_radius),
                )
                .child(
                    self.panel
                        .clone()
                        .unwrap_or_else(|| SizedBox::shrink().into()),
                )
                .into();
            let panel = if self.modal {
                let change = &self.on_open_change;
                let panel = dialog(panel, Role::Dialog, self.label.clone(), change.clone());
                in_place(panel, change.clone())
            } else {
                panel
            };
            children.push(
                match self.side.resolve(direction) {
                    Side::Left | Side::Start => Positioned::new(panel).left(0.).top(0.).bottom(0.),
                    Side::Right | Side::End => Positioned::new(panel).right(0.).top(0.).bottom(0.),
                    Side::Top => Positioned::new(panel).left(0.).top(0.).right(0.),
                    Side::Bottom => Positioned::new(panel).left(0.).right(0.).bottom(0.),
                }
                .into(),
            );
        }
        Stack::new(children).fit(StackFit::Passthrough).into()
    }
}

impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        Builder::new(move |context| {
            value.build(&current_control_theme(context), text_direction(context))
        })
        .into()
    }
}

pub type Trigger = crate::popup::Trigger;
pub type Portal = crate::popup::Portal;
pub type Popup = crate::popup::Popup;

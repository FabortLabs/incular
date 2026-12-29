//! Flutter's `SearchBar`, `SearchAnchor` and `SearchController`
//! (`material/search_anchor.dart`) with the Material 3 defaults.

use std::{rc::Rc, time::Duration};

use incular_animation::{AnimationController, AnimationStatus, Curve};
use incular_config::{Constraints, CrossAxisAlignment, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{Color, Lerp, Offset, Rect, Size};
use incular_widgets::{
    AnimatedBuilder, AnimatedOpacity, BorderRadius, BuildContext, ClipRect, Column, ConstrainedBox,
    Container, Directionality, EditableText, Expanded, GestureDetector, HitTestBehavior, ListView,
    MediaQuery, Opacity, OverlayPortal, Positioned, Row, SizedBox, Stack, Text,
    TextEditingController, TransientRole, Widget,
};

use super::{Revision, theme_of};
use crate::{Divider, IconButton, Icons};

/// Flutter's `SearchController`: the query text and whether the search view
/// is open.
#[derive(Clone)]
pub struct SearchController {
    text: TextEditingController,
    open: Rc<std::cell::Cell<bool>>,
    revision: Revision,
}

impl Default for SearchController {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchController {
    #[must_use]
    pub fn new() -> Self {
        Self {
            text: TextEditingController::new(),
            open: Rc::new(std::cell::Cell::new(false)),
            revision: Revision::default(),
        }
    }

    /// The text field controller.
    #[must_use]
    pub fn text_controller(&self) -> &TextEditingController {
        &self.text
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.text.text()
    }

    pub fn set_text(&self, text: impl Into<String>) {
        self.text.set_text(text.into());
        self.revision.bump();
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// `SearchController.openView`.
    pub fn open_view(&self) {
        if !self.open.replace(true) {
            self.revision.bump();
        }
    }

    /// `SearchController.closeView`: closes the view, setting the query to
    /// `selected_text` when given.
    pub fn close_view(&self, selected_text: Option<String>) {
        if let Some(text) = selected_text {
            self.text.set_text(text);
        }
        if self.open.replace(false) {
            self.revision.bump();
        }
    }
}

type TextCallback = Rc<dyn Fn(&str)>;

/// Flutter's `SearchBar`: a stadium-shaped text field with leading and
/// trailing slots.
#[derive(Clone)]
pub struct SearchBar {
    controller: SearchController,
    hint_text: Option<String>,
    leading: Option<Widget>,
    trailing: Vec<Widget>,
    on_tap: Option<Rc<dyn Fn()>>,
    on_changed: Option<TextCallback>,
    on_submitted: Option<TextCallback>,
    background_color: Option<Color>,
    elevation: Option<f32>,
    padding: EdgeInsets,
    min_height: f32,
    autofocus: bool,
}

impl SearchBar {
    /// `_SearchBarDefaultsM3`: 56 high, padding 8 on both sides.
    pub const MIN_HEIGHT: f32 = 56.;

    #[must_use]
    pub fn new() -> Self {
        Self::with_controller(SearchController::new())
    }

    #[must_use]
    pub fn with_controller(controller: SearchController) -> Self {
        Self {
            controller,
            hint_text: None,
            leading: None,
            trailing: Vec::new(),
            on_tap: None,
            on_changed: None,
            on_submitted: None,
            background_color: None,
            elevation: None,
            padding: EdgeInsets::symmetric(8., 0.),
            min_height: Self::MIN_HEIGHT,
            autofocus: false,
        }
    }

    #[must_use]
    pub fn controller(&self) -> &SearchController {
        &self.controller
    }

    #[must_use]
    pub fn hint_text(mut self, hint: impl Into<String>) -> Self {
        self.hint_text = Some(hint.into());
        self
    }

    #[must_use]
    pub fn leading(mut self, leading: impl Into<Widget>) -> Self {
        self.leading = Some(leading.into());
        self
    }

    #[must_use]
    pub fn trailing(mut self, trailing: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        self.trailing = trailing.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_changed(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_changed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_submitted(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_submitted = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = Some(elevation);
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }

    /// Focuses the field when it is first built and nothing else has focus.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }
}

impl Default for SearchBar {
    fn default() -> Self {
        Self::new()
    }
}

impl From<SearchBar> for Widget {
    fn from(bar: SearchBar) -> Self {
        incular_widgets::Builder::new(move |context| {
            let theme = theme_of(context);
            let scheme = &theme.core().color_scheme;
            let text = &theme.core().text_theme;
            let mut field = EditableText::new(bar.controller.text.clone())
                .autofocus(bar.autofocus)
                .center_single_line_vertically(true)
                .content_padding(incular_config::EdgeInsets::all(8.))
                .style(text.body_large.clone().color(scheme.on_surface))
                .placeholder_color(scheme.on_surface_variant)
                .cursor_color(scheme.primary);
            if let Some(hint) = &bar.hint_text {
                field = field.placeholder(hint.clone());
            }
            if let Some(on_changed) = bar.on_changed.clone() {
                field = field.on_changed(move |value| on_changed(value));
            }
            if let Some(on_submitted) = bar.on_submitted.clone() {
                field = field.on_submit(move |value| on_submitted(&value));
            }
            let mut children: Vec<Widget> = Vec::new();
            if let Some(leading) = &bar.leading {
                children.push(leading.clone());
            }
            children.push(
                Expanded::new(
                    Container::new()
                        .padding(EdgeInsets::symmetric(8., 0.))
                        .child(field),
                )
                .into(),
            );
            children.extend(bar.trailing.iter().cloned());
            let content: Widget =
                ConstrainedBox::new(
                    Constraints::new(0., f32::INFINITY, bar.min_height, f32::INFINITY),
                    crate::Material::new(Container::new().padding(bar.padding).child(
                        Row::new(children).cross_axis_alignment(CrossAxisAlignment::Center),
                    ))
                    .color(
                        bar.background_color
                            .unwrap_or(scheme.surface_container_high),
                    )
                    .elevation(bar.elevation.unwrap_or(6.))
                    .border_radius(BorderRadius::circular(bar.min_height / 2.)),
                )
                .into();
            match bar.on_tap.clone() {
                Some(on_tap) => GestureDetector::new(content)
                    .on_tap(move || on_tap())
                    .into(),
                None => content,
            }
        })
        .into()
    }
}

type SuggestionsBuilder = Rc<dyn Fn(&SearchController) -> Vec<Widget>>;
type AnchorBuilder = Rc<dyn Fn(&SearchController) -> Widget>;

/// Flutter's `SearchAnchor`: an anchor that opens a search view with a
/// search bar over a list of suggestions.
///
/// The view covers the anchor on desktops and the whole window on phones, and
/// grows out of the anchor in 600 ms. The suggestions are built again whenever
/// the query changes.
#[derive(Clone)]
pub struct SearchAnchor {
    controller: SearchController,
    builder: AnchorBuilder,
    suggestions_builder: SuggestionsBuilder,
    view_hint_text: Option<String>,
    view_leading: Option<Widget>,
    view_trailing: Vec<Widget>,
    view_background_color: Option<Color>,
    view_elevation: Option<f32>,
    view_constraints: Constraints,
    is_full_screen: Option<bool>,
}

impl SearchAnchor {
    #[must_use]
    pub fn new(
        builder: impl Fn(&SearchController) -> Widget + 'static,
        suggestions_builder: impl Fn(&SearchController) -> Vec<Widget> + 'static,
    ) -> Self {
        Self {
            controller: SearchController::new(),
            builder: Rc::new(builder),
            suggestions_builder: Rc::new(suggestions_builder),
            view_hint_text: None,
            view_leading: None,
            view_trailing: Vec::new(),
            view_background_color: None,
            view_elevation: None,
            // `_SearchViewDefaultsM3`.
            view_constraints: Constraints::new(360., f32::INFINITY, 240., f32::INFINITY),
            is_full_screen: None,
        }
    }

    /// Flutter's `SearchAnchor.bar`: a [`SearchBar`] that opens the view
    /// when tapped.
    #[must_use]
    pub fn bar(
        suggestions_builder: impl Fn(&SearchController) -> Vec<Widget> + 'static,
        hint: impl Into<String>,
    ) -> Self {
        let hint = hint.into();
        let bar_hint = hint.clone();
        let mut anchor = Self::new(
            move |controller| {
                let open = controller.clone();
                SearchBar::with_controller(controller.clone())
                    .hint_text(bar_hint.clone())
                    .leading(Icons::SEARCH)
                    .on_tap(move || open.open_view())
                    .on_changed({
                        let open = controller.clone();
                        move |_| open.open_view()
                    })
                    .into()
            },
            suggestions_builder,
        );
        anchor.view_hint_text = Some(hint);
        anchor
    }

    #[must_use]
    pub fn search_controller(mut self, controller: SearchController) -> Self {
        self.controller = controller;
        self
    }

    #[must_use]
    pub fn controller(&self) -> &SearchController {
        &self.controller
    }

    #[must_use]
    pub fn view_hint_text(mut self, hint: impl Into<String>) -> Self {
        self.view_hint_text = Some(hint.into());
        self
    }

    #[must_use]
    pub fn view_leading(mut self, leading: impl Into<Widget>) -> Self {
        self.view_leading = Some(leading.into());
        self
    }

    #[must_use]
    pub fn view_trailing(mut self, trailing: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        self.view_trailing = trailing.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn view_background_color(mut self, color: Color) -> Self {
        self.view_background_color = Some(color);
        self
    }

    #[must_use]
    pub fn view_elevation(mut self, elevation: f32) -> Self {
        self.view_elevation = Some(elevation);
        self
    }

    #[must_use]
    pub fn view_constraints(mut self, constraints: Constraints) -> Self {
        self.view_constraints = constraints;
        self
    }

    /// Whether the view fills the window. Defaults to true on phones.
    #[must_use]
    pub fn is_full_screen(mut self, value: bool) -> Self {
        self.is_full_screen = Some(value);
        self
    }
}

/// `_kOpenViewDuration`.
const OPEN_DURATION: Duration = Duration::from_millis(600);
/// `_kAnchorFadeDuration`.
const ANCHOR_FADE_DURATION: Duration = Duration::from_millis(150);
/// `_SearchViewDefaultsM3.fullScreenBarHeight`.
const FULL_SCREEN_BAR_HEIGHT: f32 = 72.;

impl From<SearchAnchor> for Widget {
    fn from(anchor: SearchAnchor) -> Self {
        let init = {
            let controller = anchor.controller.clone();
            move || {
                let motion = AnimationController::new(OPEN_DURATION);
                if controller.is_open() {
                    motion.set_value(1.);
                }
                motion
            }
        };
        let anchor = Rc::new(anchor);
        Widget::with_mounted_value(init, move |motion, _| {
            let (anchor, motion) = (anchor.clone(), motion.clone());
            Widget::stateful_builder(anchor.controller.revision.cell(), move |_| {
                let opening = matches!(
                    motion.status(),
                    AnimationStatus::Forward | AnimationStatus::Completed
                );
                match (anchor.controller.is_open(), opening) {
                    (true, false) => drop(motion.forward_on_next_tick()),
                    (false, true) => drop(motion.reverse_on_next_tick()),
                    _ => {}
                }
                let (anchor, progress) = (anchor.clone(), motion.clone());
                AnimatedBuilder::new(motion.clone(), move |_, _| anchor.portal(&progress)).into()
            })
        })
    }
}

impl SearchAnchor {
    fn portal(self: &Rc<Self>, motion: &AnimationController) -> Widget {
        let open = self.controller.is_open();
        let child = AnimatedOpacity::new(
            if open { 0. } else { 1. },
            ANCHOR_FADE_DURATION,
            (self.builder)(&self.controller),
        );
        let portal = OverlayPortal::new(child);
        let progress = motion.value();
        if !open && progress == 0. {
            return portal.show(false).into();
        }
        let closing = !open;
        let view = self.clone();
        let dismiss = self.controller.clone();
        portal
            .role(TransientRole::ComboBox)
            .overlay_child_layout_builder(move |context, layout| {
                view.view(
                    context,
                    layout.anchor_rect,
                    layout.overlay_size,
                    progress,
                    closing,
                )
            })
            .show(true)
            .on_dismiss(move |_| dismiss.close_view(None))
            .into()
    }

    /// `_SearchViewRoute.updateTweens`: where the open view goes.
    fn view_rect(&self, anchor: Rect, window: Size, direction: TextDirection) -> Rect {
        let limits = self.view_constraints;
        let width = anchor
            .size
            .width
            .clamp(limits.min_width(), limits.max_width())
            .min(window.width);
        let height = (window.height * 2. / 3.)
            .clamp(limits.min_height(), limits.max_height())
            .min(window.height);
        let left = match direction {
            TextDirection::Ltr => anchor.origin.x,
            TextDirection::Rtl => anchor.origin.x + anchor.size.width - width,
        };
        let origin = Offset::new(
            left.clamp(0., window.width - width),
            anchor.origin.y.clamp(0., window.height - height),
        );
        Rect::from_origin_size(origin, Size::new(width, height))
    }

    /// `_ViewContent`: a search bar, a divider and the suggestions, `progress`
    /// of the way from the anchor to their place.
    fn view(
        &self,
        context: &BuildContext<'_>,
        anchor: Rect,
        window: Size,
        progress: f32,
        closing: bool,
    ) -> Widget {
        let theme = theme_of(context);
        let scheme = &theme.core().color_scheme;
        let full_screen = self.is_full_screen.unwrap_or(matches!(
            theme.core().platform,
            TargetPlatform::Android | TargetPlatform::Ios | TargetPlatform::Fuchsia
        ));
        let target = if full_screen {
            Rect::from_origin_size(Offset::ZERO, window)
        } else {
            self.view_rect(anchor, window, Directionality::of(context))
        };
        let along = |curve: &Curve, at: f32| {
            if closing {
                1. - curve.apply(1. - at)
            } else {
                curve.apply(at)
            }
        };
        let within = |begin: f32, end: f32| ((progress - begin) / (end - begin)).clamp(0., 1.);
        let rect = anchor.lerp(&target, along(&Curve::EaseInOutCubicEmphasized, progress));

        let controller = self.controller.clone();
        let mut header = SearchBar::with_controller(controller.clone())
            .background_color(Color::TRANSPARENT)
            .elevation(0.)
            .autofocus(true)
            .leading(self.view_leading.clone().unwrap_or_else(|| {
                let controller = controller.clone();
                IconButton::new(Icons::ARROW_BACK)
                    .tooltip("Back")
                    .on_pressed(move || controller.close_view(None))
                    .into()
            }))
            .on_changed({
                let controller = controller.clone();
                move |_| controller.revision.bump()
            });
        if full_screen {
            header.min_height = FULL_SCREEN_BAR_HEIGHT;
        }
        if let Some(hint) = &self.view_hint_text {
            header = header.hint_text(hint);
        }
        if !self.view_trailing.is_empty() {
            header = header.trailing(self.view_trailing.clone());
        } else if !controller.text().is_empty() {
            let controller = controller.clone();
            header = header.trailing([IconButton::new(Icons::CLOSE)
                .tooltip("Clear text")
                .on_pressed(move || controller.set_text(""))]);
        }
        let top = if full_screen {
            MediaQuery::padding_of(context).top
        } else {
            0.
        };
        let content = Column::new([
            SizedBox::new().height(top).into(),
            Widget::from(header),
            Opacity::new(within(1. / 6., 2. / 6.), Divider::new().height(1.)).into(),
            Expanded::new(Opacity::new(
                within(133. / 600., 233. / 600.),
                ListView::new((self.suggestions_builder)(&controller)),
            ))
            .into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        // The content keeps its final size while the surface grows around it.
        let content = Stack::new([Positioned::new(content)
            .left(0.)
            .top(0.)
            .width(target.size.width)
            .height(target.size.height)]);
        let surface = crate::Material::new(ClipRect::new(content))
            .color(
                self.view_background_color
                    .unwrap_or(scheme.surface_container_high),
            )
            .elevation(self.view_elevation.unwrap_or(6.))
            .border_radius(BorderRadius::circular(if full_screen {
                28. * (1. - progress)
            } else {
                28.
            }));
        // Presses outside the view close it.
        let barrier = GestureDetector::new(SizedBox::expand())
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || controller.close_view(None));
        Stack::new([
            Widget::from(Positioned::fill(barrier)),
            Positioned::new(Opacity::new(within(0., 0.5), surface))
                .left(rect.origin.x)
                .top(rect.origin.y)
                .width(rect.size.width)
                .height(rect.size.height)
                .into(),
        ])
        .into()
    }
}

/// A suggestion for a [`SearchAnchor`]'s view: a [`ListTile`](crate::ListTile)
/// that closes the view with its text.
#[must_use]
pub fn search_suggestion(controller: &SearchController, text: impl Into<String>) -> Widget {
    let text = text.into();
    let controller = controller.clone();
    crate::ListTile::new(Text::new(text.clone()))
        .on_tap(move || controller.close_view(Some(text.clone())))
        .into()
}

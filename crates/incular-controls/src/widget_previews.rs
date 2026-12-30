//! Design-system-neutral controls for a widget preview host.

use incular_config::{Brightness, WrapAlignment, WrapCrossAlignment};
use incular_core::{Transform, ValueNotifier};
use incular_widgets::{
    Builder, RawTooltip, Row, SizedBox, Text, TransformationController, Widget, Wrap,
    widget_previews::restart::PreviewSoftRestart,
};

use crate::{Button, ButtonVariant, slider};

/// The controls and viewport share this transform. External edits refresh
/// the percentage and slider, and zoom controls replace the transform with
/// a uniform scale (or the identity on reset).
#[derive(Clone, Debug)]
pub struct PreviewZoomControls {
    controller: TransformationController,
}

impl PreviewZoomControls {
    pub const MIN_SCALE: f32 = 1.;
    pub const MAX_SCALE: f32 = 4.;
    pub const ZOOM_STEP: f32 = 0.25;

    #[must_use]
    pub const fn new(controller: TransformationController) -> Self {
        Self { controller }
    }

    #[must_use]
    pub fn scale(&self) -> f32 {
        let scale = self.controller.value().coefficients()[0] as f32;
        if scale.is_finite() {
            scale
        } else {
            Self::MIN_SCALE
        }
    }

    pub fn set_scale(&self, scale: f32) {
        if scale.is_finite() {
            self.controller.set_value(Transform::scale(
                scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE),
            ));
        }
    }

    pub fn zoom_in(&self) {
        let scale = self.scale();
        if scale < Self::MAX_SCALE {
            self.set_scale(scale + Self::ZOOM_STEP);
        }
    }

    pub fn zoom_out(&self) {
        let scale = self.scale();
        if scale > Self::MIN_SCALE {
            self.set_scale(scale - Self::ZOOM_STEP);
        }
    }

    pub fn reset(&self) {
        self.controller.set_value(Transform::IDENTITY);
    }
}

fn button(
    label: &'static str,
    key: &'static str,
    enabled: bool,
    click: impl Fn() + 'static,
) -> Widget {
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .enabled(enabled)
        .on_click(click);
    Widget::from(RawTooltip::new(label, button)).with_key(key)
}

impl From<PreviewZoomControls> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(controls: PreviewZoomControls) -> Self {
        // Reuse the slider's value and focus node when the shared preview
        // transform changes, rather than replacing a focused control.
        let slider = slider::Root::new()
            .range(
                PreviewZoomControls::MIN_SCALE,
                PreviewZoomControls::MAX_SCALE,
            )
            .step(f32::EPSILON)
            .interaction_step(if cfg!(any(target_os = "ios", target_os = "macos")) {
                0.3
            } else {
                0.15
            })
            .track_extent(100.)
            .on_value_change({
                let controls = controls.clone();
                move |scale| controls.set_scale(scale)
            });
        Builder::new(move |_| {
            let scale = controls.scale();
            let label = format!("{:.0}%", (f64::from(scale) * 100.).round());
            let out = controls.clone();
            let input = controls.clone();
            let reset = controls.clone();
            Wrap::new([
                button(
                    "Zoom out",
                    "preview.zoom.out",
                    scale > PreviewZoomControls::MIN_SCALE,
                    move || out.zoom_out(),
                ),
                Widget::from(slider.clone().value(scale)).with_key("preview.zoom.slider"),
                button(
                    "Zoom in",
                    "preview.zoom.in",
                    scale < PreviewZoomControls::MAX_SCALE,
                    move || input.zoom_in(),
                ),
                button(
                    "Reset zoom",
                    "preview.zoom.reset",
                    scale != PreviewZoomControls::MIN_SCALE,
                    move || reset.reset(),
                ),
                Widget::from(SizedBox::new().width(42.).child(Text::new(&label)))
                    .with_key("preview.zoom.percentage"),
            ])
            .spacing(2.)
            .run_spacing(4.)
            .alignment(WrapAlignment::Center)
            .cross_axis_alignment(WrapCrossAlignment::Center)
            .into()
        })
        .into()
    }
}

/// Requests a full previewer restart through the host-provided callback.
///
/// This is separate from restarting an individual mounted preview and does
/// not itself own or launch a preview process.
#[must_use]
pub fn previewer_restart_button(request_hot_restart: impl Fn() + 'static) -> Widget {
    button(
        "Restart the Widget Previewer",
        "preview.restart.host",
        true,
        request_hot_restart,
    )
}

/// A selected-file filter toggle. Without an Editor service it occupies no
/// space; a failed preference write leaves the setting and previews intact.
pub fn preview_file_filter_toggle<T: 'static, E: 'static>(
    filter: incular_widgets::widget_previews::file_filter::PreviewFileFilter<T>,
    persist: impl Fn(&'static str, bool) -> Result<(), E> + 'static,
    on_error: impl Fn(E) + 'static,
) -> Widget {
    let persist = std::rc::Rc::new(persist);
    let on_error = std::rc::Rc::new(on_error);
    Builder::new(move |_| {
        if !filter.toggle_visible() {
            return SizedBox::shrink().into();
        }
        let enabled = filter.enabled();
        let filter = filter.clone();
        let persist = persist.clone();
        let on_error = on_error.clone();
        let toggle = Button::new("Filter by selected file")
            .variant(if enabled {
                ButtonVariant::Default
            } else {
                ButtonVariant::Ghost
            })
            .on_click(move || {
                if let Err(error) = filter.toggle(|key, value| persist(key, value)) {
                    on_error(error);
                }
            });
        Widget::from(RawTooltip::new("Filter by selected file", toggle))
            .with_key("preview.filter.selected-file")
    })
    .into()
}

/// Borderless preview search editing and its conditional clear action.
#[derive(Clone)]
pub struct PreviewSearchControls {
    search: incular_widgets::widget_previews::search::PreviewSearch,
    focus_node: incular_widgets::FocusNode,
    on_last_field: Option<std::rc::Rc<dyn Fn(&'static str)>>,
}

impl PreviewSearchControls {
    #[must_use]
    pub fn new(search: incular_widgets::widget_previews::search::PreviewSearch) -> Self {
        Self {
            search,
            focus_node: incular_widgets::FocusNode::new(),
            on_last_field: None,
        }
    }

    #[must_use]
    pub fn focus_node(mut self, node: incular_widgets::FocusNode) -> Self {
        self.focus_node = node;
        self
    }

    /// Lets the host surface the notice when the last active field is selected.
    #[must_use]
    pub fn on_last_field(mut self, notify: impl Fn(&'static str) + 'static) -> Self {
        self.on_last_field = Some(std::rc::Rc::new(notify));
        self
    }
}

impl From<PreviewSearchControls> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(controls: PreviewSearchControls) -> Self {
        use incular_widgets::{
            EditableText, ExcludeSemantics, Expanded, GestureDetector, HitTestBehavior, Semantics,
            TextFieldTapRegion,
        };
        let menu = search_fields_menu(controls.search.clone(), controls.on_last_field);
        let input = Builder::new({
            let editor = controls.search.editing_controller();
            let focus = controls.focus_node;
            move |context| {
                let theme = crate::theme::current_control_theme(context);
                Widget::from(
                    EditableText::new(editor.clone())
                        .center_single_line_vertically(true)
                        .placeholder("Search previews")
                        .placeholder_color(theme.colors.foreground_muted)
                        .size(incular_core::Size::new(0., 26.))
                        .content_padding(incular_config::EdgeInsets::symmetric(8., 4.))
                        .style(theme.typography.body.clone().color(theme.colors.foreground))
                        .cursor_color(theme.colors.foreground)
                        .focus_node(focus.clone()),
                )
                .with_key("preview.search.editor")
            }
        });
        let clear = Builder::new(move |context| {
            if controls.search.query().is_empty() {
                return SizedBox::shrink().into();
            }
            let theme = crate::theme::current_control_theme(context);
            let clear_on_tap = controls.search.clone();
            let clear_on_action = controls.search.clone();
            let hit = GestureDetector::new(SizedBox::new().width(40.).height(26.).child(
                incular_widgets::Center::new(Text::new("×").color(theme.colors.foreground)),
            ))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || clear_on_tap.clear());
            let semantic = Semantics::new(hit)
                .role(incular_semantics::Role::Button)
                .label("Clear search")
                .on_tap(move || clear_on_action.clear());
            Widget::from(TextFieldTapRegion::new(RawTooltip::new(
                "Clear search",
                semantic,
            )))
            .with_key("preview.search.clear")
        });
        let icon = Widget::from(ExcludeSemantics::new(
            SizedBox::from_size(incular_core::Size::new(26., 26.)).child(
                incular_widgets::Center::new(Builder::new(|context| {
                    search_icon(
                        crate::theme::current_control_theme(context)
                            .colors
                            .foreground_muted,
                    )
                })),
            ),
        ))
        .with_key("preview.search.icon");
        let field = Widget::from(Row::new([icon, Expanded::new(input).into(), clear.into()]))
            .with_key("preview.search.field");
        Row::new([Widget::from(Expanded::new(field)), menu]).into()
    }
}

fn search_icon(color: incular_core::Color) -> Widget {
    use incular_core::{Offset, Rect, Size};
    use incular_rendering::{Canvas, CornerRadii, LineCap, PathBuilder, Stroke};
    use std::sync::Arc;

    let mut path = PathBuilder::default();
    path.rounded_rect(
        Rect::from_origin_size(Offset::new(2., 2.), Size::new(9., 9.)),
        CornerRadii::uniform(4.5),
    )
    .move_to(Offset::new(10., 10.))
    .line_to(Offset::new(14., 14.));
    let mut canvas = Canvas::default();
    canvas.stroke_path(
        Arc::new(path.build()),
        color,
        Stroke {
            width: 1.5,
            cap: LineCap::Round,
            ..Stroke::default()
        },
    );
    incular_widgets::CustomPaint::new(Size::new(16., 16.), canvas.finish()).into()
}

fn search_fields_menu(
    search: incular_widgets::widget_previews::search::PreviewSearch,
    on_last_field: Option<std::rc::Rc<dyn Fn(&'static str)>>,
) -> Widget {
    use incular_config::TransientRole;
    use incular_widgets::{
        Column, OverlayPortal, widget_previews::search::PreviewSearchField as Field,
    };

    const FIELDS: [(Field, &str, &str); 4] = [
        (Field::Group, "Group name", "preview.search.field.group"),
        (Field::Name, "Preview name", "preview.search.field.name"),
        (
            Field::Script,
            "Containing script",
            "preview.search.field.script",
        ),
        (
            Field::Package,
            "Containing package",
            "preview.search.field.package",
        ),
    ];
    let open = ValueNotifier::new(false);
    Builder::new(move |context| {
        let checked_all = FIELDS
            .iter()
            .all(|(field, _, _)| search.field_enabled(*field));
        let trigger = Button::new("Search fields")
            .variant(if checked_all {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Default
            })
            .on_click({
                let open = open.clone();
                move || {
                    open.set_value(!open.value());
                }
            });
        let trigger = Widget::from(RawTooltip::new("Search fields", trigger))
            .with_key("preview.search.filters");
        let visible = open.value();
        let mut portal = OverlayPortal::new(trigger)
            .role(TransientRole::Menu)
            .show(visible)
            .on_dismiss({
                let open = open.clone();
                move |_| {
                    open.set_value(false);
                }
            });
        if visible {
            let theme = crate::theme::current_control_theme(context);
            let items = FIELDS.map(|(field, label, key)| {
                let search = search.clone();
                let open = open.clone();
                let on_last_field = on_last_field.clone();
                Widget::from(
                    crate::Checkbox::new(search.field_enabled(field))
                        .label(label)
                        .on_changed(move |_| {
                            open.set_value(false);
                            if !search.toggle_field(field)
                                && let Some(notify) = &on_last_field
                            {
                                notify("At least one search field must remain enabled.");
                            }
                        }),
                )
                .with_key(key)
            });
            let content = Column::new(items).main_axis_size(incular_config::MainAxisSize::Min);
            portal = portal.overlay_child(incular_widgets::ColoredBox::new(
                theme.colors.background,
                content,
            ));
        }
        portal.into()
    })
    .into()
}

/// Restarts just the mounted preview, not the host or any other preview.
pub fn preview_soft_restart_button(
    restart: incular_widgets::widget_previews::restart::PreviewSoftRestart,
) -> Widget {
    button("Hot restart", "preview.restart.soft", true, move || {
        restart.request();
    })
}

/// The three controls associated with a single preview. Share the backing
/// values with the preview's viewport, brightness scope, and restart boundary.
#[derive(Clone)]
pub struct PreviewCardControls {
    zoom: PreviewZoomControls,
    brightness: ValueNotifier<Brightness>,
    restart: PreviewSoftRestart,
}

impl PreviewCardControls {
    #[must_use]
    pub fn new(
        transform: TransformationController,
        brightness: ValueNotifier<Brightness>,
        restart: PreviewSoftRestart,
    ) -> Self {
        Self {
            zoom: PreviewZoomControls::new(transform),
            brightness,
            restart,
        }
    }
}

impl From<PreviewCardControls> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(controls: PreviewCardControls) -> Self {
        let brightness = controls.brightness;
        let toggle = Builder::new(move |_| {
            let label = match brightness.value() {
                Brightness::Light => "Switch to dark mode",
                Brightness::Dark => "Switch to light mode",
            };
            let brightness = brightness.clone();
            button(label, "preview.brightness.toggle", true, move || {
                let next = match brightness.value() {
                    Brightness::Light => Brightness::Dark,
                    Brightness::Dark => Brightness::Light,
                };
                brightness.set_value(next);
            })
        });
        Wrap::new([
            Widget::from(controls.zoom).with_key("preview.zoom.controls"),
            Wrap::new([toggle.into(), preview_soft_restart_button(controls.restart)])
                .spacing(10.)
                .run_spacing(8.)
                .alignment(WrapAlignment::Center)
                .cross_axis_alignment(WrapCrossAlignment::Center)
                .into(),
        ])
        .spacing(16.)
        .run_spacing(8.)
        .alignment(WrapAlignment::Center)
        .cross_axis_alignment(WrapCrossAlignment::Center)
        .into()
    }
}

/// Layout mode selected by the widget preview toolbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewLayout {
    #[default]
    Grid,
    List,
}

type FileFilterControl = (Widget, std::rc::Rc<dyn Fn() -> bool>);

/// Controls for the entire preview host, including its empty state. The host
/// uses the shared layout and inspector values to render its preview pane.
#[derive(Clone)]
pub struct PreviewToolbar {
    search: PreviewSearchControls,
    layout: ValueNotifier<PreviewLayout>,
    inspector_visible: ValueNotifier<bool>,
    restart: std::rc::Rc<dyn Fn()>,
    file_filter: Option<FileFilterControl>,
}

impl PreviewToolbar {
    #[must_use]
    pub fn new(
        search: PreviewSearchControls,
        layout: ValueNotifier<PreviewLayout>,
        inspector_visible: ValueNotifier<bool>,
        restart: impl Fn() + 'static,
    ) -> Self {
        Self {
            search,
            layout,
            inspector_visible,
            restart: std::rc::Rc::new(restart),
            file_filter: None,
        }
    }

    /// Builds the preview surface with its actual optional inspector pane.
    /// The visibility notifier is shared with the toolbar button. Moving the
    /// preview between the full surface and the split preserves its subtree.
    #[must_use]
    pub fn with_inspector_pane(
        self,
        gallery: impl Into<Widget>,
        inspector: impl Into<Widget>,
    ) -> Widget {
        use incular_widgets::{Column, Expanded, widget_previews::preview_inspector_pane};

        let visible = self.inspector_visible.clone();
        let preview = Column::new([Widget::from(Expanded::new(gallery)), self.into()]);
        preview_inspector_pane(preview, inspector, visible)
    }

    /// Installs the selected-file control only while an Editor service is
    /// available. Hiding it must not remove or defocus the search field.
    #[must_use]
    pub fn file_filter<T: 'static, E: 'static>(
        mut self,
        filter: incular_widgets::widget_previews::file_filter::PreviewFileFilter<T>,
        persist: impl Fn(&'static str, bool) -> Result<(), E> + 'static,
        on_error: impl Fn(E) + 'static,
    ) -> Self {
        let visibility = filter.clone();
        self.file_filter = Some((
            preview_file_filter_toggle(filter, persist, on_error),
            std::rc::Rc::new(move || visibility.toggle_visible()),
        ));
        self
    }
}

impl From<PreviewToolbar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(toolbar: PreviewToolbar) -> Self {
        use incular_config::EdgeInsets;
        use incular_widgets::{LayoutBuilder, Padding, Semantics};

        let search = Widget::from(toolbar.search);
        let layout = Builder::new(move |_| {
            let selected = toolbar.layout.value();
            let make = |label, mode| {
                let layout = toolbar.layout.clone();
                let has_mode = selected == mode;
                let button = Button::new(label)
                    .variant(if has_mode {
                        ButtonVariant::Default
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_click(move || {
                        layout.set_value(mode);
                    });
                Widget::from(Semantics::new(button).selected(has_mode))
            };
            Wrap::new([
                make("Grid", PreviewLayout::Grid).with_key("preview.layout.grid"),
                make("List", PreviewLayout::List).with_key("preview.layout.list"),
            ])
            .spacing(2.)
            .run_spacing(8.)
            .into()
        });
        let inspector = Builder::new(move |_| {
            let selected = toolbar.inspector_visible.value();
            let visible = toolbar.inspector_visible.clone();
            let button = Button::new("Widget Inspector")
                .variant(if selected {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Ghost
                })
                .on_click(move || {
                    visible.set_value(!visible.value());
                });
            Widget::from(Semantics::new(button).selected(selected))
        });
        let layout = Widget::from(layout).with_key("preview.layout.selector");
        let inspector = Widget::from(inspector).with_key("preview.inspector.toggle");
        let restart = previewer_restart_button(move || (toolbar.restart)());
        let file_filter = toolbar.file_filter;
        Padding::new(
            EdgeInsets::from_ltrb(20., 0., 20., 20.),
            LayoutBuilder::new(move |_, constraints| {
                let width = constraints.max_width();
                let search_width = if width < 480. { width } else { 218. };
                // Keep the same parent and the same keyed children when the
                // available width changes. Search focus and canvas scroll
                // must not be rebuilt just to rearrange the controls.
                let file = file_filter.as_ref().filter(|(_, visible)| visible());
                let children = [
                    Some(
                        Widget::from(SizedBox::new().width(search_width).child(search.clone()))
                            .with_key("preview.search.controls"),
                    ),
                    Some(layout.clone()),
                    file.map(|(widget, _)| widget.clone().with_key("preview.file-filter.controls")),
                    Some(inspector.clone()),
                    Some(restart.clone()),
                ];
                Wrap::new(children.into_iter().flatten())
                    .spacing(10.)
                    .run_spacing(8.)
                    .cross_axis_alignment(WrapCrossAlignment::Center)
                    .into()
            }),
        )
        .into()
    }
}

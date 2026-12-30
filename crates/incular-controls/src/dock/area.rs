//! The widget that shows a dock layout.

use std::{collections::HashMap, hash::Hash, rc::Rc};

use incular_config::{StackFit, TargetPlatform};
use incular_core::input::{Code, KeyboardEvent, Modifiers};
use incular_core::{Rect, Size};
use incular_semantics::Role;
use incular_widgets::{
    BorderRadius, BuildContext, Builder, Clip, ClipRRect, Container, DefaultTextStyle,
    ExcludeFocus, Focus, IconTheme, IconThemeData, IgnorePointer, KeyEventResult, LayoutBuilder,
    Listener, Offstage, Positioned, Semantics, Stack, TickerMode, Widget, WindowRegistry,
};

use super::{
    controller::{Core, DockController},
    divider, drag, floating,
    geometry::{Geometry, GroupBox, Metrics},
    layout::{DockSide, DropZone},
    strip,
};
use crate::theme::{ControlTheme, current_control_theme};

/// What a [`DockArea`] shows for one pane.
#[derive(Clone)]
pub struct Pane {
    pub(super) title: Rc<str>,
    pub(super) content: Widget,
    pub(super) icon: Option<Widget>,
    pub(super) closable: bool,
    pub(super) floatable: bool,
    pub(super) min_size: Option<Size>,
    on_close: Option<Rc<dyn Fn() -> bool>>,
}

impl Pane {
    /// A pane with a title for its tab. It can close and float.
    ///
    /// The content keeps its state while the pane moves around the area or
    /// hides behind another tab. A torn-off window has a widget tree of its
    /// own, so state that has to follow the pane there belongs in a signal or
    /// a controller that both can read.
    #[must_use]
    pub fn new(title: impl Into<Rc<str>>, content: impl Into<Widget>) -> Self {
        Self {
            title: title.into(),
            content: content.into(),
            icon: None,
            closable: true,
            floatable: true,
            min_size: None,
            on_close: None,
        }
    }

    /// Shows a small widget before the title.
    #[must_use]
    pub fn icon(mut self, icon: impl Into<Widget>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Whether the user can close it.
    #[must_use]
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// Whether the user can tear it off.
    #[must_use]
    pub fn floatable(mut self, floatable: bool) -> Self {
        self.floatable = floatable;
        self
    }

    /// The smallest size of the content. Dividers stop there.
    #[must_use]
    pub fn min_size(mut self, size: Size) -> Self {
        self.min_size = Some(size);
        self
    }

    /// Runs when the user closes the pane. Return `false` to keep it open,
    /// for example to ask about unsaved work first and then call
    /// [`DockController::close`].
    #[must_use]
    pub fn on_close(mut self, callback: impl Fn() -> bool + 'static) -> Self {
        self.on_close = Some(Rc::new(callback));
        self
    }

    pub(super) fn may_close(&self) -> bool {
        self.closable && self.on_close.as_ref().is_none_or(|ask| ask())
    }
}

/// Where torn-off panes go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatMode {
    /// Into native windows, or inside the area where the system has none:
    /// phones, tablets and browsers.
    #[default]
    Windows,
    /// Inside the area on every system.
    InPage,
    /// Nowhere: the user cannot tear panes off.
    Never,
}

type BuildPane<K> = Rc<dyn Fn(&K) -> Pane>;
type WrapWindow = Rc<dyn Fn(Widget) -> Widget>;

/// Shows the panes of a [`DockController`] and lets the user rearrange them.
///
/// It fills the space it gets. `pane` tells what each pane is; it runs again
/// for the open panes when a signal it reads or the set of panes changes.
#[derive(Clone)]
pub struct DockArea<K> {
    controller: DockController<K>,
    pane: BuildPane<K>,
    float: FloatMode,
    wrap_window: Option<WrapWindow>,
    empty: Option<Widget>,
}

impl<K: Clone + Eq + Hash + 'static> DockArea<K> {
    #[must_use]
    pub fn new(controller: DockController<K>, pane: impl Fn(&K) -> Pane + 'static) -> Self {
        Self {
            controller,
            pane: Rc::new(pane),
            float: FloatMode::default(),
            wrap_window: None,
            empty: None,
        }
    }

    /// Where torn-off panes go.
    #[must_use]
    pub fn float_mode(mut self, mode: FloatMode) -> Self {
        self.float = mode;
        self
    }

    /// Wraps the content of each torn-off window. A window does not inherit
    /// anything from the widgets around the area except the control theme and
    /// the text direction, so add scopes that the panes need here.
    #[must_use]
    pub fn wrap_window(mut self, wrap: impl Fn(Widget) -> Widget + 'static) -> Self {
        self.wrap_window = Some(Rc::new(wrap));
        self
    }

    /// Shows this while nothing is docked.
    #[must_use]
    pub fn empty(mut self, widget: impl Into<Widget>) -> Self {
        self.empty = Some(widget.into());
        self
    }
}

/// One build of the area, shared by everything inside it and its windows.
pub(super) struct Shell<K> {
    pub theme: Rc<ControlTheme>,
    pub float: FloatMode,
    pub direction: incular_config::TextDirection,
    /// The width of the edges that resize a panel.
    pub grip: f32,
    build: BuildPane<K>,
    wrap_window: Option<WrapWindow>,
    empty: Option<Widget>,
    panes: HashMap<K, Pane>,
}

impl<K: Eq + Hash> Shell<K> {
    pub fn pane(&self, key: &K) -> Option<Pane> {
        self.panes.get(key).cloned()
    }

    /// Describes a pane again, inside the window that shows it.
    pub fn describe(&self, key: &K) -> Pane {
        (self.build)(key)
    }

    pub fn wrap(&self, window: Widget) -> Widget {
        match &self.wrap_window {
            Some(wrap) => wrap(window),
            None => window,
        }
    }

    fn metrics(&self) -> Metrics {
        Metrics {
            tab_height: self.theme.dock.tab_height,
            divider: self.theme.dock.divider,
        }
    }

    pub fn minimum(&self, key: &K) -> Size {
        let dock = &self.theme.dock;
        self.panes
            .get(key)
            .and_then(|pane| pane.min_size)
            .unwrap_or(Size::new(dock.min_pane_width, dock.min_pane_height))
    }
}

impl<K: Clone + Eq + Hash + 'static> From<DockArea<K>> for Widget {
    fn from(area: DockArea<K>) -> Self {
        let core = area.controller.0.clone();
        let mounted = Rc::downgrade(&core);
        let id = core.id;
        let shown = Widget::from(Builder::new(move |context| build(&core, &area, context)))
            .observe_retained_mount(move |present| {
                if let Some(core) = mounted.upgrade() {
                    core.mounted(present);
                }
            })
            .with_key(id);
        // Another controller is another area, with content of its own.
        Builder::new(move |_| shown.clone()).into()
    }
}

fn build<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    area: &DockArea<K>,
    context: &BuildContext<'_>,
) -> Widget {
    core.structure.track();
    let theme = current_control_theme(context);
    let open: Vec<K> = core.read(|layout| layout.panes().cloned().collect());
    let panes = open
        .into_iter()
        .map(|key| {
            let pane = (area.pane)(&key);
            (key, pane)
        })
        .collect();
    let shell = Rc::new(Shell {
        float: area.float,
        direction: incular_widgets::Directionality::maybe_of(context).unwrap_or_default(),
        grip: match context.depend_on::<TargetPlatform>().unwrap_or_default() {
            TargetPlatform::Android | TargetPlatform::Ios => {
                theme.dock.panel_grip.max(floating::TOUCH_GRIP)
            }
            _ => theme.dock.panel_grip,
        },
        theme,
        build: area.pane.clone(),
        wrap_window: area.wrap_window.clone(),
        empty: area.empty.clone(),
        panes,
    });
    core.shell.replace(Some(shell.clone()));
    core.floats
        .sync(core, &shell, WindowRegistry::maybe_of(context), context);

    let frame = core.probe_frame.clone();
    let (core, root) = (core.clone(), core.clone());
    let body = defaults(
        &shell.theme.clone(),
        LayoutBuilder::new(move |_, constraints| {
            core.changed.track();
            arrange(&core, &shell, constraints.biggest())
        }),
    );
    Widget::frame_ticker(frame, drag::root(&root, body))
}

/// What text and icons look like in every pane, in the area and in windows.
pub(super) fn defaults(theme: &ControlTheme, child: impl Into<Widget>) -> Widget {
    let icons = IconThemeData::new()
        .size(theme.metrics.icon_size)
        .color(theme.colors.foreground);
    IconTheme::from_data(
        icons,
        DefaultTextStyle::new(theme.typography.body.clone(), child),
    )
    .into()
}

/// Places everything in one stack. A pane's content is always a direct child
/// of it, so it keeps its state wherever the pane goes.
fn arrange<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    size: Size,
) -> Widget {
    let (geometry, floating) = core.read(|layout| {
        (
            Geometry::solve(layout, size, shell.metrics(), &|key| shell.minimum(key)),
            layout.floating().to_vec(),
        )
    });
    core.strips
        .borrow_mut()
        .retain(|path, _| geometry.groups.iter().any(|group| &group.path == path));
    core.grips.borrow_mut().retain(|(split, index), _| {
        let mut dividers = geometry.dividers.iter();
        dividers.any(|divider| &divider.split == split && divider.index == *index)
    });

    let colors = &shell.theme.colors;
    let mut children: Vec<Widget> = vec![keyed(
        "ground",
        Positioned::fill(Container::empty().color(colors.border).child(
            match (&shell.empty, geometry.groups.is_empty()) {
                (Some(empty), true) => Container::with_child(empty.clone()).color(colors.surface),
                (None, true) => Container::empty().color(colors.surface),
                _ => Container::empty(),
            },
        )),
    )];
    let mut docked: Vec<(u64, Widget)> = Vec::new();
    for group in &geometry.groups {
        children.push(keyed(
            &format!("strip {:?}", group.path),
            Positioned::from_rect(group.strip, strip::build(core, shell, group)),
        ));
        for key in &group.panes {
            let showing = key == group.active_pane();
            let state = core.pane_state(key);
            if showing {
                state.shown.set(true);
            }
            if state.shown.get() {
                docked.push((
                    state.id,
                    content(core, shell, key, Some(group), group.body, showing),
                ));
            }
        }
    }
    // A stable order among the panes keeps a move from reordering the others.
    docked.sort_by_key(|(id, _)| *id);
    children.extend(docked.into_iter().map(|(_, pane)| pane));
    for divider in &geometry.dividers {
        children.push(keyed(
            &format!("divider {:?} {}", divider.split, divider.index),
            divider::build(core, shell, divider),
        ));
    }
    for entry in floating {
        if !core.floats.is_in_page(&entry.pane) {
            continue;
        }
        let rect = floating::fit(entry.rect, size, &shell.theme);
        let id = core.pane_state(&entry.pane).id;
        core.pane_state(&entry.pane).shown.set(true);
        children.push(keyed(
            &format!("panel {id}"),
            floating::panel(core, shell, &entry.pane, rect),
        ));
        let body = floating::body(rect, &shell.theme);
        children.push(content(core, shell, &entry.pane, None, body, true));
        children.push(keyed(
            &format!("grips {id}"),
            floating::grips(core, shell, &entry.pane, rect),
        ));
    }
    children.push(keyed(
        "drag",
        Positioned::fill(IgnorePointer::new(drag::overlay(core, shell))),
    ));
    core.geometry.replace(geometry);
    Stack::new(children)
        .fit(StackFit::Expand)
        .clip_behavior(Clip::HardEdge)
        .into()
}

fn keyed(key: &str, child: impl Into<Widget>) -> Widget {
    child.into().with_key(key)
}

/// A pane's content at its place. Hidden ones stay mounted, but take no
/// focus, run no animations and paint nothing.
fn content<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    key: &K,
    group: Option<&GroupBox<K>>,
    rect: Rect,
    showing: bool,
) -> Widget {
    let pane = shell
        .pane(key)
        .expect("the shell describes every open pane");
    let floating = group.is_none();
    let panel = Semantics::new(
        // The same widgets docked and floating, so that the content under
        // them keeps its state.
        ClipRRect::new(
            if floating {
                floating::content_corners(&shell.theme)
            } else {
                BorderRadius::ZERO
            },
            Container::with_child(pane.content.clone()).color(shell.theme.colors.surface),
        ),
    )
    .role(Role::TabPanel)
    .label(pane.title.to_string())
    .container(true)
    .explicit_child_nodes(true);
    let (weak, name) = (Rc::downgrade(core), key.clone());
    let keys = Focus::new(panel)
        .can_request_focus(false)
        .include_semantics(false)
        .on_key_event(move |_, event| match weak.upgrade() {
            Some(core) if !floating => content_key(&core, &name, &event),
            _ => KeyEventResult::Ignored,
        });
    let hidden = Offstage::new(TickerMode::new(
        showing,
        ExcludeFocus::new(keys).excluding(!showing),
    ))
    .offstage(!showing);
    // A press anywhere in a panel brings it to the front, whatever takes it.
    let (weak, name) = (Rc::downgrade(core), key.clone());
    let pressed = Listener::new(hidden).on_pointer_down(move |_| {
        if floating && let Some(core) = weak.upgrade() {
            core.activate(&name);
        }
    });
    Widget::from(Positioned::from_rect(rect, pressed)).with_key(core.pane_state(key).id)
}

/// Keys that work wherever the focus is inside a docked pane.
pub(super) fn content_key<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    pane: &K,
    event: &KeyboardEvent,
) -> KeyEventResult {
    if !event.state.is_down() || event.modifiers != Modifiers::CONTROL {
        return KeyEventResult::Ignored;
    }
    match event.code {
        Code::PageDown => core.step_tab(pane, 1),
        Code::PageUp => core.step_tab(pane, -1),
        _ => return KeyEventResult::Ignored,
    }
    KeyEventResult::Handled
}

/// Keys on a focused tab.
pub(super) fn tab_key<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    pane: &K,
    event: &KeyboardEvent,
) -> KeyEventResult {
    if !event.state.is_down() {
        return KeyEventResult::Ignored;
    }
    let shell = core.shell.borrow().clone();
    let Some(described) = shell.as_ref().and_then(|shell| shell.pane(pane)) else {
        return KeyEventResult::Ignored;
    };
    let side = match event.code {
        Code::ArrowLeft => Some(DockSide::Left),
        Code::ArrowRight => Some(DockSide::Right),
        Code::ArrowUp => Some(DockSide::Top),
        Code::ArrowDown => Some(DockSide::Bottom),
        _ => None,
    };
    let modifiers = event.modifiers;
    if modifiers.is_empty() {
        match event.code {
            Code::ArrowLeft => core.step_tab(pane, -1),
            Code::ArrowRight => core.step_tab(pane, 1),
            Code::Home | Code::End => {
                let edge = core.read(|layout| {
                    let (panes, _) = layout.group(pane)?;
                    if event.code == Code::Home {
                        panes.first().cloned()
                    } else {
                        panes.last().cloned()
                    }
                });
                if let Some(edge) = edge {
                    core.focus_tab(&edge);
                }
            }
            Code::Delete if described.closable => close_tab(core, pane),
            Code::Escape if core.drag.borrow().is_some() => drag::cancel(core),
            _ => return KeyEventResult::Ignored,
        }
        return KeyEventResult::Handled;
    }
    if modifiers == Modifiers::CONTROL | Modifiers::SHIFT {
        match (event.code, side) {
            (Code::PageUp, _) => shift_tab(core, pane, -1),
            (Code::PageDown, _) => shift_tab(core, pane, 1),
            (Code::Enter, _)
                if described.floatable
                    && shell.is_some_and(|shell| shell.float != FloatMode::Never) =>
            {
                core.float(pane.clone(), None);
            }
            (_, Some(side)) => {
                let next = core
                    .geometry
                    .borrow()
                    .neighbour(pane, side)
                    .map(|group| group.active_pane().clone());
                let zone = match next {
                    Some(next) => DropZone::Tab(next),
                    // Nothing on that side: make a group there.
                    None => DropZone::Beside(pane.clone(), side),
                };
                let _ = core.dock(pane.clone(), zone);
                core.focus_tab(pane);
            }
            _ => return KeyEventResult::Ignored,
        }
        return KeyEventResult::Handled;
    }
    content_key(core, pane, event)
}

/// Closes a tab from the keyboard, which goes on to the tab that takes its
/// place, or else to the first group.
fn close_tab<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>, pane: &K) {
    let beside = core.read(|layout| {
        let (panes, _) = layout.group(pane)?;
        panes.iter().find(|open| *open != pane).cloned()
    });
    core.request_close(pane);
    let next = core.read(|layout| {
        if layout.contains(pane) {
            return None;
        }
        let first = || layout.panes().find(|open| !layout.is_floating(open));
        let (panes, active) = layout.group(beside.as_ref().or_else(first)?)?;
        panes.get(active).cloned()
    });
    if let Some(next) = next {
        core.focus_tab(&next);
    }
}

/// Moves a tab within its strip.
fn shift_tab<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>, pane: &K, step: isize) {
    let index = core.read(|layout| {
        let (panes, _) = layout.group(pane)?;
        panes
            .iter()
            .position(|open| open == pane)?
            .checked_add_signed(step)
    });
    if let Some(index) = index {
        let _ = core.dock(pane.clone(), DropZone::TabAt(pane.clone(), index));
        core.focus_tab(pane);
    }
}

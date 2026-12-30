//! Panes in native windows of their own.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::Hash,
    rc::{Rc, Weak},
};

use incular_core::{Offset, Rect, reactivity::DependencySource};
use incular_platform::{WindowKind, WindowOptions, WindowPlacement, WindowPositioner};
use incular_widgets::{
    BuildContext, Builder, Clip, Column, Container, Directionality, Expanded, Semantics, Widget,
    WindowController, WindowDelegate, WindowOpenError, WindowRegistry,
};

use super::{
    area::{FloatMode, Shell, defaults},
    controller::Core,
    drag, floating,
    layout::DockLayout,
};
use crate::ControlThemeScope;

/// A phone or a browser has no second window beside the first.
const HAS_WINDOWS: bool = !cfg!(any(
    target_family = "wasm",
    target_os = "android",
    target_os = "ios"
));

/// How each floating pane shows.
enum Float {
    Window(WindowController, Rc<OpenedWindow>),
    /// The system has no window for it, so the area shows it.
    InPage,
    /// It waits until the area knows its own place, from which the window's
    /// place counts.
    Waiting,
}

/// Tells one window of a pane from the next, since a closed one says that it
/// is gone after another may have opened.
struct OpenedWindow;

pub(super) struct Floats<K> {
    shown: RefCell<HashMap<K, Float>>,
    /// The area's description changed, which its windows also show.
    described: DependencySource,
}

impl<K> Default for Floats<K> {
    fn default() -> Self {
        Self {
            shown: RefCell::default(),
            described: DependencySource::default(),
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> Floats<K> {
    pub fn is_in_page(&self, pane: &K) -> bool {
        matches!(self.shown.borrow().get(pane), Some(Float::InPage))
    }

    /// Whether a pane still shows in this window and not in a later one.
    fn is_opened(&self, pane: &K, opened: &Weak<OpenedWindow>) -> bool {
        matches!(
            self.shown.borrow().get(pane),
            Some(Float::Window(_, now)) if Weak::as_ptr(opened) == Rc::as_ptr(now)
        )
    }

    pub fn activate_window(&self, pane: &K) {
        if let Some(Float::Window(window, _)) = self.shown.borrow().get(pane) {
            window.activate();
        }
    }

    /// Where the windows are now, in the coordinates of an area at `area` in
    /// its window. One whose place the system does not tell is left out.
    pub fn window_rects(&self, area: Option<Offset>) -> Vec<(K, Rect)> {
        let Some(area) = area else { return Vec::new() };
        let shown = self.shown.borrow();
        shown
            .iter()
            .filter_map(|(pane, float)| {
                let Float::Window(window, _) = float else {
                    return None;
                };
                let origin = window.offset_from_parent()? - area;
                let size = window.data()?.content_size;
                Some((pane.clone(), Rect::from_origin_size(origin, size)))
            })
            .collect()
    }

    /// Closes a pane's window, if it has one, without docking the pane.
    pub fn close_window(&self, pane: &K) {
        let float = self.shown.borrow_mut().remove(pane);
        if let Some(Float::Window(window, _)) = float {
            window.close();
        }
    }

    /// Closes the windows that a new layout puts somewhere else. The system
    /// can't move a satellite, so the area opens another one there.
    pub fn close_moved(&self, now: &DockLayout<K>, next: &DockLayout<K>) {
        for entry in now.floating() {
            if next.floating().iter().any(|new| new.pane == entry.pane)
                && !next.floating().contains(entry)
            {
                self.close_window(&entry.pane);
            }
        }
    }

    pub fn close_all(&self) {
        let shown = std::mem::take(&mut *self.shown.borrow_mut());
        for float in shown.into_values() {
            if let Float::Window(window, _) = float {
                window.close();
            }
        }
    }

    /// Opens a window for each floating pane that has none, and closes those
    /// whose pane docked or closed. Runs while the area builds.
    pub fn sync(
        &self,
        core: &Rc<Core<K>>,
        shell: &Rc<Shell<K>>,
        registry: Option<WindowRegistry>,
        context: &BuildContext<'_>,
    ) {
        let floating = core.read(|layout| layout.floating().to_vec());
        let gone: Vec<Float> = {
            let mut shown = self.shown.borrow_mut();
            let stale: Vec<K> = shown
                .iter()
                .filter(|(pane, float)| {
                    let kept = floating.iter().any(|entry| &entry.pane == *pane);
                    let windows = shell.float == FloatMode::Windows;
                    !kept || (matches!(float, Float::Window(..)) && !windows)
                })
                .map(|(pane, _)| pane.clone())
                .collect();
            stale.iter().filter_map(|pane| shown.remove(pane)).collect()
        };
        for float in gone {
            if let Float::Window(window, _) = float {
                window.close();
            }
        }
        let place = registry
            .filter(|_| HAS_WINDOWS && shell.float == FloatMode::Windows)
            .zip(WindowController::maybe_of(context).map(|window| window.id()));
        let origin = core.probe.origin.get();
        if place.is_some() && origin.is_none() {
            core.probe.found.track();
        }
        for entry in floating {
            let title = shell.pane(&entry.pane).map(|pane| pane.title);
            if let Some(Float::Window(window, _)) = self.shown.borrow().get(&entry.pane) {
                let title = title.as_deref().unwrap_or_default();
                if window.data().is_some_and(|data| &*data.title != title) {
                    window.set_title(title);
                }
                continue;
            }
            if place.is_some() && origin.is_none() {
                self.shown.borrow_mut().insert(entry.pane, Float::Waiting);
                continue;
            }
            let window = place.as_ref().and_then(|(registry, parent)| {
                let title = title.as_deref().unwrap_or_default();
                let mut options =
                    WindowOptions::satellite(title, *parent, WindowPositioner::default())
                        .with_placement(WindowPlacement::at_point(
                            entry.rect.origin + origin.unwrap_or_default(),
                        ));
                options.initial_logical_size = entry.rect.size;
                options.background_color = shell.theme.colors.surface;
                open(registry, options, core, &entry.pane)
            });
            let float = window.unwrap_or(Float::InPage);
            self.shown.borrow_mut().insert(entry.pane, float);
        }
        self.described.notify();
    }
}

fn open<K: Clone + Eq + Hash + 'static>(
    registry: &WindowRegistry,
    options: WindowOptions,
    core: &Rc<Core<K>>,
    pane: &K,
) -> Option<Float> {
    let parent = registry.controller(options.parent?);
    let open = |options: WindowOptions| {
        let opened = Rc::new(OpenedWindow);
        let delegate = delegate(parent.clone(), core, pane, &opened);
        let window = registry.open(options, content(core, pane), delegate)?;
        Ok(Float::Window(window, opened))
    };
    match open(options.clone()) {
        Ok(window) => Some(window),
        // Wayland does not let an app place its windows. There the pane gets
        // an ordinary one.
        Err(WindowOpenError::Unsupported(WindowKind::Satellite)) => {
            let mut options = options.with_kind(WindowKind::Regular);
            options.parent = None;
            options.placement = None;
            open(options).ok()
        }
        Err(_) => None,
    }
}

/// Closing a torn-off window docks its pane again.
fn delegate<K: Clone + Eq + Hash + 'static>(
    parent: WindowController,
    core: &Rc<Core<K>>,
    pane: &K,
    opened: &Rc<OpenedWindow>,
) -> WindowDelegate {
    let (weak, pane) = (Rc::downgrade(core), pane.clone());
    let opened = Rc::downgrade(opened);
    let (closing, name, window) = (weak.clone(), pane.clone(), opened.clone());
    let closing = move || {
        if let Some(core) = closing.upgrade()
            && core.floats.is_opened(&name, &window)
        {
            core.remember_windows();
        }
    };
    WindowDelegate::new()
        .on_closing(closing)
        .on_destroyed(move || {
            let Some(core) = weak.upgrade() else { return };
            // The area forgets a window before it closes it, so this one was
            // closed by its user or went with its parent. With the parent the
            // area goes too, and the layout keeps the pane floating.
            let known = core.floats.is_opened(&pane, &opened);
            if known {
                core.floats.shown.borrow_mut().remove(&pane);
            }
            if known && parent.is_open() {
                core.dock_back(&pane);
            }
        })
}

fn content<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>, pane: &K) -> Widget {
    let (weak, pane) = (Rc::downgrade(core), pane.clone());
    Builder::new(move |context| {
        let Some(core) = weak.upgrade() else {
            return incular_widgets::SizedBox::shrink().into();
        };
        core.floats.described.track();
        // The window closes once the area is gone.
        let Some(shell) = core.shell.borrow().clone() else {
            return incular_widgets::SizedBox::shrink().into();
        };
        let theme = shell.theme.clone();
        let described = shell.describe(&pane);
        let this = WindowController::maybe_of(context);
        let area = Rc::downgrade(&core);
        let origin = move || {
            let offset = this.as_ref()?.client_offset_from_parent()?;
            Some(offset - area.upgrade()?.probe.origin.get()?)
        };
        let header = Container::with_child(floating::header(&core, &shell, &pane, true, origin))
            .height(theme.dock.tab_height)
            .color(theme.colors.surface_variant);
        let body = Semantics::new(
            Container::with_child(described.content)
                .color(theme.colors.surface)
                .clip_behavior(Clip::HardEdge),
        )
        .role(incular_semantics::Role::TabPanel)
        .label(described.title.to_string())
        .container(true)
        .explicit_child_nodes(true);
        let column = Column::new([Widget::from(header), Expanded::new(body).into()])
            .cross_axis_alignment(incular_config::CrossAxisAlignment::Stretch);
        let styled = defaults(&theme, column);
        let themed = ControlThemeScope::new((*theme).clone(), styled);
        let content = Directionality::new(shell.direction, shell.wrap(themed.into()));
        drag::root(&core, content)
    })
    .into()
}

//! Incular Studio, a small code editor.
//!
//! It opens its own source code and shows the pieces a desktop tool needs:
//! resizable panes, a lazy project tree, tabs over a highlighted text editor,
//! a command palette with shortcuts, workspace search, settings, three themes,
//! four languages (one of them right to left) and a layout that survives a
//! restart. On a phone it shows one pane at a time.

mod commands;
mod highlight;
#[path = "../ui/icons.rs"]
mod icons;
mod localization;
mod project;
mod restoration;
mod state;
mod theme;
mod views;

use self::{
    commands::StudioCommand,
    restoration::RestorationData,
    state::StudioState,
    theme::StudioTheme,
    views::{
        activity_bar, bottom_panel, command_palette, components::View, editor, inspector,
        project_tree, settings, status_bar, title_bar,
    },
};
use incular::prelude::*;
use incular::widgets::{StackFit, internal::SplitView};
use std::rc::Rc;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

/// Windows narrower than this show one pane at a time.
const COMPACT_WIDTH: f32 = 640.0;

fn main() {
    let tree_rows = std::env::var("INCULAR_STUDIO_STRESS_TREE")
        .ok()
        .and_then(|rows| rows.parse().ok())
        .unwrap_or(0);
    let state = Rc::new(StudioState::new(
        &RestorationData::load_or_default(),
        tree_rows,
    ));
    let options = WindowOptions {
        initial_logical_size: Size::new(1280.0, 800.0),
        ..WindowOptions::new("Incular Studio")
    };
    let app = Application::new_with_options(options, move |cx| build_studio(cx, &state))
        .expect("valid Incular Studio application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    if let Err(err) = incular::run(app) {
        eprintln!("Incular Studio runtime error: {err:?}");
    }
}

fn build_studio(cx: &BuildContext, state: &Rc<StudioState>) -> Widget {
    let locale = state.locale.get();
    let width = cx.viewport().width;
    let view = View {
        state: state.clone(),
        theme: Rc::new(StudioTheme::for_mode(state.theme_mode.get())),
        locale,
        strings: locale.strings(),
        width,
        compact: width < COMPACT_WIDTH,
    };
    let workspace = if state.settings_open.get() {
        settings::build(&view)
    } else if view.compact {
        compact_panes(&view)
    } else {
        panes(&view)
    };
    let main = Row::new([
        activity_bar::build(&view),
        view.line(Axis::Vertical),
        Expanded::new(workspace).into(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch);
    let window = Column::new([
        title_bar::build(&view),
        view.line(Axis::Horizontal),
        Expanded::new(main).into(),
        view.line(Axis::Horizontal),
        status_bar::build(&view),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch);
    let mut layers: Vec<Widget> = vec![window.into()];
    if state.palette_open.get() {
        layers.push(command_palette::build(&view));
    }

    let shortcuts = state.clone();
    let root = KeyboardListener::new(Stack::new(layers).fit(StackFit::Expand))
        .focus_node(state.root_focus.clone())
        .autofocus(true)
        .include_semantics(false)
        .on_key(move |event| on_key(&shortcuts, &event));
    let page = Container::new()
        .color(view.theme.surface)
        .child(SafeArea::new(root));
    Directionality::new(locale.direction(), page).into()
}

fn on_key(state: &StudioState, event: &KeyboardEvent) -> bool {
    if event.state != KeyState::Down {
        return false;
    }
    if event.code == Code::Escape && state.palette_open.get() {
        state.set_palette_open(false);
        return true;
    }
    let command = StudioCommand::for_key(event);
    if let Some(command) = command {
        state.run(command);
    }
    command.is_some()
}

/// The explorer, the editor, the inspector and the panel, with dividers to
/// drag between them.
fn panes(view: &View) -> Widget {
    let state = &view.state;
    let color = view.theme.border;
    let split = |view: SplitView| view.divider_color(color).divider_hit_extent(6.0);
    let resize = |size: &Signal<f32>, direction: f32, min: f32, max: f32| {
        let size = size.clone();
        move |delta: f32| {
            size.set(delta.mul_add(direction, size.get()).clamp(min, max));
        }
    };

    let mut center = editor::build(view);
    if state.bottom_panel_visible.get() {
        let height = &state.bottom_panel_height;
        center = split(SplitView::vertical(center, bottom_panel::build(view)))
            .second_extent(height.get())
            .on_split_changed(resize(height, -1.0, 100.0, 480.0))
            .into();
    }
    if state.inspector_visible.get() {
        let width = &state.inspector_width;
        center = split(SplitView::horizontal(center, inspector::build(view)))
            .second_extent(width.get())
            .on_split_changed(resize(width, -1.0, 180.0, 420.0))
            .into();
    }
    if state.sidebar_visible.get() {
        let width = &state.sidebar_width;
        center = split(SplitView::horizontal(project_tree::build(view), center))
            .first_extent(width.get())
            .on_split_changed(resize(width, 1.0, 160.0, 480.0))
            .into();
    }
    center
}

/// The explorer until a file is picked, then the editor over the panel.
fn compact_panes(view: &View) -> Widget {
    let state = &view.state;
    if state.sidebar_visible.get() {
        return project_tree::build(view);
    }
    let mut panes = vec![Expanded::new(editor::build(view)).into()];
    if state.bottom_panel_visible.get() {
        panes.push(view.line(Axis::Horizontal));
        panes.push(
            SizedBox::new()
                .height(state.bottom_panel_height.get())
                .child(bottom_panel::build(view))
                .into(),
        );
    }
    Column::new(panes)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .into()
}

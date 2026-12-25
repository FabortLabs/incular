//! The state of the studio: a signal for each value a view reads, so a change
//! rebuilds only what shows it.

use super::{
    commands::StudioCommand, localization::StudioLocale, project, restoration::RestorationData,
    theme::ThemeMode,
};
use incular::prelude::*;
use std::{collections::HashSet, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Problems,
    Search,
    Output,
    Canvas,
}

/// A row of the explorer.
#[derive(Clone, Debug)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub depth: usize,
}

impl TreeNode {
    #[must_use]
    pub fn folder(name: &str, path: &str, depth: usize) -> Self {
        Self {
            name: name.to_owned(),
            path: path.to_owned(),
            is_dir: true,
            depth,
        }
    }

    #[must_use]
    pub fn file(path: &str, depth: usize) -> Self {
        Self {
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            path: path.to_owned(),
            is_dir: false,
            depth,
        }
    }
}

/// An open file with its own text, caret, undo history and scroll position.
#[derive(Clone)]
pub struct DocumentTab {
    pub path: String,
    pub title: String,
    pub is_dirty: Signal<bool>,
    pub controller: TextEditingController,
    pub scroll: ScrollController,
    pub focus_node: FocusNode,
    /// The line and column of the caret, counted from one.
    pub caret: Signal<(usize, usize)>,
}

impl PartialEq for DocumentTab {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

impl DocumentTab {
    #[must_use]
    pub fn new(path: &str, text: String) -> Self {
        let controller = TextEditingController::with_text(text);
        controller.set_selection(TextSelection::collapsed(0));
        Self {
            path: path.to_owned(),
            title: path.rsplit('/').next().unwrap_or(path).to_owned(),
            is_dirty: Signal::new(false),
            controller,
            scroll: ScrollController::new(),
            focus_node: FocusNode::new(),
            caret: Signal::new((1, 1)),
        }
    }

    /// Reads the caret position from the editor.
    pub fn sync_caret(&self) {
        let caret = self.controller.with_value(|value| {
            let before = &value.text[..value.selection.extent];
            let line = before.rsplit('\n').next().unwrap_or(before);
            (before.matches('\n').count() + 1, line.chars().count() + 1)
        });
        self.caret.set(caret);
    }

    /// Puts the caret at the start of `line`.
    fn go_to(&self, line: usize) {
        let offset = self.controller.with_value(|value| {
            value
                .text
                .split_inclusive('\n')
                .take(line.saturating_sub(1))
                .map(str::len)
                .sum()
        });
        self.controller
            .set_selection(TextSelection::collapsed(offset));
        self.sync_caret();
        self.focus_node.request_focus();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResult {
    pub path: String,
    pub line: usize,
    pub preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub path: String,
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Info,
}

pub struct StudioState {
    pub sidebar_width: Signal<f32>,
    pub inspector_width: Signal<f32>,
    pub bottom_panel_height: Signal<f32>,
    pub sidebar_visible: Signal<bool>,
    pub inspector_visible: Signal<bool>,
    pub bottom_panel_visible: Signal<bool>,
    pub bottom_tab: Signal<BottomTab>,
    pub settings_open: Signal<bool>,
    pub theme_mode: Signal<ThemeMode>,
    pub locale: Signal<StudioLocale>,
    pub zoom_level: Signal<f32>,

    /// Holds the focus, and so the shortcuts, while no text input does.
    pub root_focus: FocusNode,
    pub palette_open: Signal<bool>,
    pub palette_focus: FocusNode,
    pub palette_input: TextEditingController,
    pub palette_query: Signal<String>,

    pub nodes: Rc<Vec<TreeNode>>,
    pub collapsed: Signal<HashSet<String>>,
    pub tree_scroll: ScrollController,

    pub documents: Signal<Vec<DocumentTab>>,
    pub active_tab: Signal<usize>,
    pub problems: Rc<Vec<Problem>>,
    pub output: Signal<Vec<String>>,

    pub search_input: TextEditingController,
    pub search_focus: FocusNode,
    pub search_query: Signal<String>,
    pub search_results: Signal<Rc<Vec<SearchResult>>>,

    pub font_size: Signal<f32>,
    pub tab_size: Signal<u32>,
    pub word_wrap: Signal<bool>,
    pub auto_save: Signal<bool>,
}

impl StudioState {
    #[must_use]
    pub fn new(restoration: &RestorationData, tree_rows: usize) -> Self {
        let documents: Vec<_> = ["views/editor.rs", "main.rs", "theme.rs", "Cargo.toml"]
            .into_iter()
            .map(|path| DocumentTab::new(path, project::contents(path)))
            .collect();
        let nodes = project::nodes(tree_rows);
        let output = vec![format!(
            "Opened incular-studio with {} files",
            project::files().count()
        )];
        Self {
            sidebar_width: Signal::new(restoration.sidebar_width),
            inspector_width: Signal::new(restoration.inspector_width),
            bottom_panel_height: Signal::new(restoration.bottom_panel_height),
            sidebar_visible: Signal::new(restoration.sidebar_visible),
            inspector_visible: Signal::new(restoration.inspector_visible),
            bottom_panel_visible: Signal::new(restoration.bottom_panel_visible),
            bottom_tab: Signal::new(BottomTab::Problems),
            settings_open: Signal::new(false),
            theme_mode: Signal::new(ThemeMode::from_name(&restoration.theme_mode)),
            locale: Signal::new(StudioLocale::from_code(&restoration.locale_code)),
            zoom_level: Signal::new(restoration.zoom_level),
            root_focus: FocusNode::new(),
            palette_open: Signal::new(false),
            palette_focus: FocusNode::new(),
            palette_input: TextEditingController::new(),
            palette_query: Signal::new(String::new()),
            collapsed: Signal::new(
                nodes
                    .iter()
                    .filter(|node| node.is_dir && node.path == "tests")
                    .map(|node| node.path.clone())
                    .collect(),
            ),
            nodes: Rc::new(nodes),
            tree_scroll: ScrollController::new(),
            active_tab: Signal::new(restoration.active_tab_index.min(documents.len() - 1)),
            documents: Signal::new(documents),
            problems: Rc::new(find_problems()),
            output: Signal::new(output),
            search_input: TextEditingController::new(),
            search_focus: FocusNode::new(),
            search_query: Signal::new(String::new()),
            search_results: Signal::new(Rc::default()),
            font_size: Signal::new(restoration.editor_font_size),
            tab_size: Signal::new(restoration.tab_size),
            word_wrap: Signal::new(restoration.word_wrap),
            auto_save: Signal::new(restoration.auto_save),
        }
    }

    #[must_use]
    pub fn active_document(&self) -> Option<DocumentTab> {
        self.documents.get().get(self.active_tab.get()).cloned()
    }

    /// The height of a line of code in the editor.
    #[must_use]
    pub fn line_height(&self) -> f32 {
        (self.font_size.get() * 1.6).round()
    }

    /// Shows a file in the editor, in its open tab or in a new one beside the
    /// active tab.
    pub fn open(&self, path: &str) {
        self.settings_open.set(false);
        let mut documents = self.documents.get();
        let index = documents
            .iter()
            .position(|document| document.path == path)
            .unwrap_or_else(|| {
                let index = documents.len().min(self.active_tab.get() + 1);
                documents.insert(index, DocumentTab::new(path, project::contents(path)));
                index
            });
        self.documents.set(documents);
        self.active_tab.set(index);
        self.log(format!("Opened {path}"));
    }

    /// Opens a file and scrolls it to `line`.
    pub fn open_at(&self, path: &str, line: usize) {
        self.open(path);
        if let Some(document) = self.active_document() {
            document.go_to(line);
            document
                .scroll
                .jump_to(line.saturating_sub(5) as f32 * self.line_height());
        }
    }

    pub fn close_tab(&self, index: usize) {
        let mut documents = self.documents.get();
        if index >= documents.len() {
            return;
        }
        documents.remove(index);
        let active = self.active_tab.get();
        if active > index || active >= documents.len() {
            self.active_tab.set(active.saturating_sub(1));
        }
        self.documents.set(documents);
    }

    fn step_tab(&self, step: usize) {
        let count = self.documents.get().len();
        if count > 0 {
            self.active_tab.set((self.active_tab.get() + step) % count);
        }
    }

    pub fn show_panel(&self, tab: BottomTab) {
        self.settings_open.set(false);
        self.bottom_tab.set(tab);
        self.bottom_panel_visible.set(true);
    }

    /// Lists every line of the project that contains `query`.
    pub fn search(&self, query: &str) {
        let needle = query.to_lowercase();
        let mut found = Vec::new();
        if needle.len() > 1 {
            for (path, text) in project::files() {
                for (index, line) in text.lines().enumerate() {
                    if line.to_lowercase().contains(&needle) {
                        found.push(SearchResult {
                            path: path.to_owned(),
                            line: index + 1,
                            preview: line.trim().to_owned(),
                        });
                    }
                }
            }
        }
        self.search_query.set(query.to_owned());
        self.search_results.set(Rc::new(found));
    }

    pub fn set_palette_open(&self, open: bool) {
        self.palette_input.set_text("");
        self.palette_query.set(String::new());
        self.palette_open.set(open);
        if open {
            self.palette_focus.request_focus();
        } else {
            self.focus_editor();
        }
    }

    /// Gives the keyboard to the open file, or to the shortcuts without one.
    fn focus_editor(&self) {
        match self.active_document() {
            Some(document) if !self.settings_open.get() => document.focus_node.request_focus(),
            _ => self.root_focus.request_focus(),
        };
    }

    pub fn log(&self, line: String) {
        self.output.update(|lines| lines.push(line));
    }

    /// Runs a command from the palette, a button or a shortcut.
    pub fn run(&self, command: StudioCommand) {
        let toggle = |signal: &Signal<bool>| {
            signal.set(!signal.get());
        };
        let zoom = |factor: f32| {
            let level = (self.zoom_level.get() * factor).clamp(0.5, 3.0);
            self.zoom_level.set(level);
        };
        if command == StudioCommand::CommandPalette {
            return self.set_palette_open(!self.palette_open.get());
        }
        if self.palette_open.get() {
            self.set_palette_open(false);
        }
        match command {
            StudioCommand::CommandPalette => {}
            StudioCommand::NewFile => {
                let untitled = |number| format!("untitled-{number}.rs");
                let documents = self.documents.get();
                let taken = |path: &String| documents.iter().any(|open| open.path == *path);
                if let Some(path) = (1..).map(untitled).find(|path| !taken(path)) {
                    self.open(&path);
                }
            }
            StudioCommand::SaveFile => {
                if let Some(document) = self.active_document() {
                    document.is_dirty.set(false);
                    self.log(format!("Saved {} in memory", document.path));
                }
            }
            StudioCommand::CloseTab => self.close_tab(self.active_tab.get()),
            StudioCommand::NextTab => self.step_tab(1),
            StudioCommand::PrevTab => self.step_tab(self.documents.get().len().max(1) - 1),
            StudioCommand::FindInWorkspace => {
                self.show_panel(BottomTab::Search);
                self.search_focus.request_focus();
            }
            StudioCommand::ToggleSidebar => toggle(&self.sidebar_visible),
            StudioCommand::ToggleInspector => toggle(&self.inspector_visible),
            StudioCommand::ToggleBottomPanel => toggle(&self.bottom_panel_visible),
            StudioCommand::OpenSettings => toggle(&self.settings_open),
            StudioCommand::ToggleTheme => {
                self.theme_mode.set(self.theme_mode.get().next());
            }
            StudioCommand::ToggleWrap => toggle(&self.word_wrap),
            StudioCommand::ZoomIn => zoom(1.25),
            StudioCommand::ZoomOut => zoom(0.8),
            StudioCommand::ResetZoom => {
                self.zoom_level.set(1.0);
            }
        }
        if !matches!(
            command,
            StudioCommand::FindInWorkspace | StudioCommand::SaveFile | StudioCommand::ToggleTheme
        ) {
            self.focus_editor();
        }
        self.persist();
    }

    /// Writes the layout and the settings for the next launch.
    pub fn persist(&self) {
        let saved = RestorationData {
            sidebar_width: self.sidebar_width.get(),
            inspector_width: self.inspector_width.get(),
            bottom_panel_height: self.bottom_panel_height.get(),
            sidebar_visible: self.sidebar_visible.get(),
            inspector_visible: self.inspector_visible.get(),
            bottom_panel_visible: self.bottom_panel_visible.get(),
            active_tab_index: self.active_tab.get(),
            theme_mode: self.theme_mode.get().name().to_owned(),
            locale_code: self.locale.get().code().to_owned(),
            editor_font_size: self.font_size.get(),
            word_wrap: self.word_wrap.get(),
            tab_size: self.tab_size.get(),
            auto_save: self.auto_save.get(),
            zoom_level: self.zoom_level.get(),
        }
        .save();
        if let Err(error) = saved {
            self.log(format!("Could not save the workspace: {error}"));
        }
    }
}

/// Reviews the project's own source: silenced lints, overlong lines and
/// undocumented functions.
fn find_problems() -> Vec<Problem> {
    let mut problems = Vec::new();
    for (path, text) in project::files() {
        let mut documented = false;
        for (index, line) in text.lines().enumerate() {
            let length = line.chars().count();
            let (severity, message) = if length > 100 {
                (
                    Severity::Warning,
                    format!("line is {length} characters long, the limit is 100"),
                )
            } else if line.trim_start().starts_with("#[allow(") || line.starts_with("#![allow(") {
                (
                    Severity::Info,
                    format!("lint silenced by `{}`", line.trim()),
                )
            } else if line.starts_with("pub fn ") && !documented {
                (
                    Severity::Info,
                    "missing documentation for a function".to_owned(),
                )
            } else {
                documented = line.starts_with("///") || (documented && line.starts_with("#["));
                continue;
            };
            problems.push(Problem {
                severity,
                path: path.to_owned(),
                line: index + 1,
                message,
            });
        }
    }
    problems
}

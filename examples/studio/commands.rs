//! The commands of the studio, with their titles and keyboard shortcuts.

use incular::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StudioCommand {
    NewFile,
    SaveFile,
    CloseTab,
    NextTab,
    PrevTab,
    CommandPalette,
    FindInWorkspace,
    ToggleSidebar,
    ToggleInspector,
    ToggleBottomPanel,
    OpenSettings,
    ToggleTheme,
    ToggleWrap,
    ZoomIn,
    ZoomOut,
    ResetZoom,
}

impl StudioCommand {
    /// Every command, in the order the palette lists them.
    pub const ALL: [Self; 16] = [
        Self::NewFile,
        Self::SaveFile,
        Self::CloseTab,
        Self::NextTab,
        Self::PrevTab,
        Self::CommandPalette,
        Self::FindInWorkspace,
        Self::ToggleSidebar,
        Self::ToggleInspector,
        Self::ToggleBottomPanel,
        Self::OpenSettings,
        Self::ToggleTheme,
        Self::ToggleWrap,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ResetZoom,
    ];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::NewFile => "File: New File",
            Self::SaveFile => "File: Save",
            Self::CloseTab => "View: Close Active Tab",
            Self::NextTab => "View: Next Tab",
            Self::PrevTab => "View: Previous Tab",
            Self::CommandPalette => "View: Show Command Palette",
            Self::FindInWorkspace => "Search: Find in Workspace",
            Self::ToggleSidebar => "View: Toggle Explorer",
            Self::ToggleInspector => "View: Toggle Inspector",
            Self::ToggleBottomPanel => "View: Toggle Bottom Panel",
            Self::OpenSettings => "Preferences: Open Settings",
            Self::ToggleTheme => "Preferences: Switch Color Theme",
            Self::ToggleWrap => "Editor: Toggle Word Wrap",
            Self::ZoomIn => "Canvas: Zoom In",
            Self::ZoomOut => "Canvas: Zoom Out",
            Self::ResetZoom => "Canvas: Reset Zoom",
        }
    }

    /// The modifiers and the key that run the command, and how to write them.
    fn shortcut(self) -> (Modifiers, Code, &'static str) {
        const CTRL: Modifiers = Modifiers::CONTROL;
        const SHIFT: Modifiers = CTRL.union(Modifiers::SHIFT);
        match self {
            Self::NewFile => (CTRL, Code::KeyN, "Ctrl+N"),
            Self::SaveFile => (CTRL, Code::KeyS, "Ctrl+S"),
            Self::CloseTab => (CTRL, Code::KeyW, "Ctrl+W"),
            Self::NextTab => (CTRL, Code::PageDown, "Ctrl+PageDown"),
            Self::PrevTab => (CTRL, Code::PageUp, "Ctrl+PageUp"),
            Self::CommandPalette => (SHIFT, Code::KeyP, "Ctrl+Shift+P"),
            Self::FindInWorkspace => (SHIFT, Code::KeyF, "Ctrl+Shift+F"),
            Self::ToggleSidebar => (CTRL, Code::KeyB, "Ctrl+B"),
            Self::ToggleInspector => (SHIFT, Code::KeyI, "Ctrl+Shift+I"),
            Self::ToggleBottomPanel => (CTRL, Code::KeyJ, "Ctrl+J"),
            Self::OpenSettings => (CTRL, Code::Comma, "Ctrl+,"),
            Self::ToggleTheme => (SHIFT, Code::KeyL, "Ctrl+Shift+L"),
            Self::ToggleWrap => (Modifiers::ALT, Code::KeyZ, "Alt+Z"),
            Self::ZoomIn => (CTRL, Code::Equal, "Ctrl+="),
            Self::ZoomOut => (CTRL, Code::Minus, "Ctrl+-"),
            Self::ResetZoom => (CTRL, Code::Digit0, "Ctrl+0"),
        }
    }

    #[must_use]
    pub fn shortcut_label(self) -> &'static str {
        self.shortcut().2
    }

    /// The command a key press runs. The command key works like Ctrl.
    #[must_use]
    pub fn for_key(event: &KeyboardEvent) -> Option<Self> {
        let mut pressed = event.modifiers
            & (Modifiers::CONTROL | Modifiers::META | Modifiers::SHIFT | Modifiers::ALT);
        if pressed.contains(Modifiers::META) {
            pressed.remove(Modifiers::META);
            pressed.insert(Modifiers::CONTROL);
        }
        Self::ALL.into_iter().find(|command| {
            let (modifiers, code, _) = command.shortcut();
            code == event.code && modifiers == pressed
        })
    }
}

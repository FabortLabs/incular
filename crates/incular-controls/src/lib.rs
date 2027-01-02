//! # incular-controls
//!
//! Platform-neutral, styled, ready-to-use desktop UI controls and design tokens
//! for the Incular framework.

pub mod alert_dialog;
pub mod app;
pub mod autocomplete;
pub mod avatar;
pub mod button;
pub mod chart;
pub mod checkbox;
pub mod checkbox_group;
pub mod collapsible;
pub mod combobox;
pub mod composite;
pub mod containers;
pub mod context_menu;
pub mod data_grid;
pub mod dialog;
mod direction;
pub mod dock;
pub mod drawer;
pub mod field;
pub mod fieldset;
pub mod form;
pub mod icons;
#[doc(hidden)]
pub mod ink;
pub mod menu;
pub mod menubar;
pub mod meter;
mod modal;
pub mod navigation_menu;
pub mod number_field;
pub mod otp_field;
pub mod overlay;
pub mod popover;
pub mod popup;
pub mod prelude;
pub mod preview_card;
pub mod progress;
pub mod radio;
pub mod scroll_area;
pub mod scrollbar;
pub mod select;
pub mod selection;
pub mod separator;
pub mod slider;
pub mod styles;
pub mod switch;
pub mod tabs;
pub mod text_context_menu;
pub mod text_input;
pub mod theme;
pub mod toast;
pub mod toggle;
pub mod toggle_group;
pub mod toolbar;
pub mod tooltip;
pub mod tree_view;
pub mod widget_previews;

pub use app::ControlThemeScope;
pub use avatar::Root as Avatar;
pub use button::{Button, GhostButton, IconButton, PrimaryButton};
pub use checkbox::CheckedState;
pub use composite::{CompositeController, CompositeItem, CompositeOrientation, Slot};
pub use containers::{Card, Divider};
pub use data_grid::{DataGrid, DataGridController, GridColumn};
pub use dock::{DockArea, DockController, DockLayout, DockNode, DropZone, Pane};
pub use icons::ControlIcon;
pub use meter::Root as Meter;
pub use progress::Root as Progress;
pub use scrollbar::Scrollbar;
pub use selection::{Checkbox, Radio, Switch};
pub use styles::{
    ButtonLayerBuilder, ButtonStyle, ButtonVariant, CardStyle, ControlState, DividerStyle,
    IconAlignment, SelectionStyle, SplashFactory, StateColor, StateTable, StateValue,
    TapTargetSize, TextFieldStyle,
};
pub use text_input::{DocumentEditor, Input, TextArea, TextField};
pub use theme::{
    AlertDialogTheme, AutocompleteTheme, AvatarTheme, ButtonTheme, CheckboxGroupTheme,
    CheckboxTheme, ContextMenuTheme, ControlColors, ControlDensity, ControlMetrics, ControlMotion,
    ControlTheme, ControlTypography, DockTheme, DrawerTheme, ElevationTokens, GroupTheme,
    InputTheme, MenuTheme, MenubarTheme, MeterTheme, MotionTokens, NavigationMenuTheme,
    PaletteTokens, PopupTheme, ProgressTheme, RadioTheme, RadiusTokens, ScrollAreaTheme,
    ScrollbarTheme, SliderTheme, SpacingTokens, SwitchTheme, TabsTheme, ToastTheme,
    ToggleGroupTheme, TooltipTheme, TreeTheme, current_control_theme,
};
pub use toast::Root as Toast;
pub use tree_view::{
    TreeController, TreeDrag, TreeDragGroup, TreeError, TreeMove, TreeNode, TreePlace, TreeRow,
    TreeSelection, TreeView,
};

const EDITOR_SELECTION_COLOR: incular_core::Color = incular_core::Color::rgba(72, 120, 220, 150);

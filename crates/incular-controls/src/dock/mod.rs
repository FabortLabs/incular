//! Dockable panes: tabs in resizable splits that the user rearranges by
//! dragging and can tear off into windows of their own.
//!
//! A [`DockController`] owns a [`DockLayout`], which only names panes. A
//! [`DockArea`] shows it and asks the application what each name stands for:
//!
//! ```
//! use incular_controls::dock::{DockArea, DockController, DockLayout, DockNode, Pane};
//! use incular_widgets::{Text, Widget};
//!
//! let controller = DockController::new(DockLayout::new(DockNode::row([
//!     DockNode::pane("files").weight(1.),
//!     DockNode::column([
//!         DockNode::tabs(["main.rs", "lib.rs"]).weight(3.),
//!         DockNode::pane("terminal"),
//!     ])
//!     .weight(4.),
//! ])));
//! let area: Widget = DockArea::new(controller.clone(), |name: &&str| {
//!     Pane::new(*name, Text::new(format!("This is {name}")))
//! })
//! .into();
//! # let _ = area;
//!
//! // Save it as text, and read it back.
//! let saved = controller.layout().to_string();
//! let restored = DockLayout::parse(&saved, |name| {
//!     ["files", "main.rs", "lib.rs", "terminal"].into_iter().find(|known| *known == name)
//! });
//! assert_eq!(restored.unwrap(), controller.layout());
//! ```

mod area;
mod controller;
mod divider;
mod drag;
mod floating;
mod geometry;
mod layout;
mod strip;
mod text;
mod windows;

pub use area::{DockArea, FloatMode, Pane};
pub use controller::DockController;
pub use layout::{DockError, DockLayout, DockNode, DockNodeKind, DockSide, DropZone, FloatingPane};
pub use text::DockLayoutParseError;

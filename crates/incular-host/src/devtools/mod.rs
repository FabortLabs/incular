//! The part of DevTools that runs in the app's process, the same under every
//! shell: commands from the connection, frame records, debug overlays that are
//! drawn outside the widget tree, and the widget picker.
//!
//! A shell starts an [`incular_devtools::AgentHandle`], gives it to a
//! [`runner::DevToolsState`], and calls that
//! - when the agent wakes it ([`runner::DevToolsState::drain`]),
//! - with each frame it lays out ([`runner::DevToolsState::frame_update`] and
//!   [`runner::DevToolsState::paint_overlay`]),
//! - and with each frame it shows ([`runner::DevToolsState::frame_presented`]).

mod automation;
mod frames;
pub mod overlay;
pub mod runner;

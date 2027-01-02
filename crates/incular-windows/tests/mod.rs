//! Integration tests of `incular-windows`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "advanced_input_capabilities.rs"]
mod advanced_input_capabilities;
#[path = "application_shell.rs"]
mod application_shell;
#[path = "application_shell_capabilities.rs"]
mod application_shell_capabilities;
#[path = "badge_picture.rs"]
mod badge_picture;
#[path = "display_placement.rs"]
mod display_placement;
#[path = "link_command.rs"]
mod link_command;
#[path = "platform_menu.rs"]
mod platform_menu;
#[path = "system_environment.rs"]
mod system_environment;
#[path = "toast.rs"]
mod toast;
#[path = "transient_surface.rs"]
mod transient_surface;

//! What the registry says about a scheme. Here, on every host, tests reach it.

use std::path::Path;

/// Who opens a scheme now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handler {
    /// The command line of the scheme.
    pub command: Option<String>,
    /// The id of the Incular app that wrote it.
    pub app_id: Option<String>,
}

/// The command that starts `program` with a link. `None` for a path that the
/// registry cannot hold as it is.
#[must_use]
pub fn link_command(program: &Path) -> Option<String> {
    let program = program.to_str()?;
    // A verbatim path is not one that Explorer starts.
    let program = program.strip_prefix(r"\\?\").unwrap_or(program);
    // Explorer replaces %1 in all of the command.
    (!program.contains(['"', '%'])).then(|| format!("\"{program}\" \"%1\""))
}

/// Whether the app `app_id` should write `command`: nobody opens the scheme
/// yet, an earlier copy of the app does, or a program that is gone. Another
/// app, and one that an installer registered, keeps it.
pub fn should_register(
    current: &Handler,
    app_id: &str,
    command: &str,
    exists: impl FnOnce(&Path) -> bool,
) -> bool {
    match &current.command {
        None => true,
        Some(current_command) if current_command == command => false,
        Some(_) if current.app_id.as_deref() == Some(app_id) => true,
        Some(current_command) => {
            // Without a whole path, there is no telling that it is gone.
            program(current_command).is_some_and(|program| !exists(program))
        }
    }
}

/// The program of a command line that names it with its whole path, in quotes.
fn program(command: &str) -> Option<&Path> {
    let (program, _) = command.strip_prefix('"')?.split_once('"')?;
    program
        .split_once(':')
        .is_some_and(|(drive, _)| drive.len() == 1)
        .then(|| Path::new(program))
}

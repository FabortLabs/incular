//! Which registry entries of a scheme the app writes.

use incular_windows::link_command::{Handler, link_command, should_register};
use std::path::Path;

#[test]
fn the_command_quotes_the_program_and_the_link() {
    let command = |program: &str| link_command(Path::new(program));
    let expected = r#""C:\My Apps\notes.exe" "%1""#;
    assert_eq!(command(r"C:\My Apps\notes.exe").as_deref(), Some(expected));
    assert_eq!(
        command(r"\\?\C:\My Apps\notes.exe").as_deref(),
        Some(expected)
    );
    assert_eq!(command(r"C:\100%1\notes.exe"), None);
}

#[test]
fn the_app_takes_no_scheme_from_another_app() {
    const OURS: &str = r#""C:\new\notes.exe" "%1""#;
    let registers = |command: Option<&str>, app_id: Option<&str>, exists: bool| {
        let current = Handler {
            command: command.map(str::to_owned),
            app_id: app_id.map(str::to_owned),
        };
        should_register(&current, "com.example.notes", OURS, |_| exists)
    };
    let other = Some(r#""C:\other\app.exe" "%1""#);
    assert!(registers(None, None, false), "nobody has it");
    assert!(!registers(Some(OURS), Some("com.example.notes"), true));
    assert!(registers(other, Some("com.example.notes"), true), "moved");
    assert!(!registers(other, Some("com.example.other"), true));
    assert!(!registers(other, None, true), "an installer registered it");
    assert!(registers(other, None, false), "that program is gone");
    assert!(!registers(Some("app.exe %1"), None, false), "cannot tell");
}

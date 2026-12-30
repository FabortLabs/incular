//! What Windows reads about a notification and hands back for a click.

use incular_platform::notifications::{DeclaredApp, Notification};
use incular_windows::toast::{Identity, response, tag, xml};
use std::path::Path;

#[test]
fn text_cannot_leave_its_place() {
    let notification = Notification::new("<b>\"Tea\" & cake</b>")
        .id("tea")
        .body("One\nTwo")
        .data("'\"<&>")
        .action("longer", "Steep > 4")
        .silent();
    let xml = xml(&notification);
    assert!(
        xml.contains("<text>&lt;b&gt;&quot;Tea&quot; &amp; cake&lt;/b&gt;</text>"),
        "{xml}"
    );
    assert!(xml.contains("<text>One&#10;Two</text>"), "{xml}");
    assert!(xml.contains("content=\"Steep &gt; 4\""), "{xml}");
    assert!(xml.contains("<audio silent=\"true\"/>"), "{xml}");

    // What Windows hands back once it has read the XML.
    let clicked = |attribute: &str| {
        let start = xml.find(attribute).expect(attribute) + attribute.len();
        let value = xml[start..].split('"').next().unwrap();
        let text = value
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&#10;", "\n")
            .replace("&amp;", "&");
        response(&text)
    };
    assert_eq!(clicked("launch=\""), Some(notification.response(None)));
    assert_eq!(
        clicked("arguments=\""),
        Some(notification.response(Some(&notification.actions[0])))
    );
    assert_eq!(response("-Embedding"), None);
}

#[test]
fn an_app_keeps_its_identity() {
    let tea = DeclaredApp::parse("com.example.tea Tea Timer").unwrap();
    let cake = DeclaredApp::parse("com.example.cake Cake").unwrap();
    let new = |app, program| Identity::new(app, Path::new(program));
    let identity = new(Some(&tea), "a.exe");
    assert_eq!(
        (&*identity.id, &*identity.name),
        ("com.example.tea", "Tea Timer")
    );
    assert_eq!(identity, new(Some(&tea), "moved.exe"));
    assert_ne!(
        identity.activator,
        new(Some(&cake), "a.exe").activator
    );
    // Version 8, of the variant that RFC 9562 describes.
    assert_eq!(identity.activator >> 76 & 0xF, 8);
    assert_eq!(identity.activator >> 62 & 0x3, 2);
    // Windows finds the same file under any case.
    assert_eq!(new(None, "Tea.exe").id, new(None, "tea.EXE").id);
    assert_ne!(new(None, "tea.exe").id, new(None, "cake.exe").id);
}

#[test]
fn long_names_become_tags_that_windows_takes() {
    assert_eq!(tag("tea"), "tea");
    let long = "🍵".repeat(33);
    assert!(tag(&long).encode_utf16().count() <= 64);
    assert_eq!(tag(&long), tag(&long));
    assert_ne!(tag(&long), tag(&"🍰".repeat(33)));
}

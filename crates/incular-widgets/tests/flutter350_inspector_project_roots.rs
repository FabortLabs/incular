//! Real root-list mutations and project source classification.
use incular_widgets::FlutterInspectorProjectRoots;

const A: &str = "/a/b/c";
const B: &str = "/d/e/f";
const C: &str = "/g/h/i";

fn configured() -> FlutterInspectorProjectRoots {
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.reset();
    roots.add([A, B, C]);
    roots
}

#[test]
fn add_multiple_directories_in_one_batch() {
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.reset();
    roots.add([A, B]);
    assert_eq!(roots.directories(), [A, B]);
}

#[test]
fn adding_batches_preserves_prior_members_and_new_batch_order() {
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.reset();
    roots.add([A]);
    roots.add([B]);
    assert_eq!(roots.directories(), [B, A]);
    roots.add(std::iter::empty::<&str>());
    assert_eq!(roots.directories(), [B, A]);
}

#[test]
fn adding_file_uris_and_repeated_paths_does_not_duplicate_entries() {
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.add([A, "file:///a/b/c", B, B]);
    assert_eq!(roots.directories(), [A, B]);
}

#[test]
fn remove_multiple_directories_at_once() {
    let mut roots = configured();
    roots.remove([A, B]);
    assert_eq!(roots.directories(), [C]);
}

#[test]
fn remove_multiple_directories_in_separate_batches() {
    let mut roots = configured();
    roots.remove([A]);
    assert_eq!(roots.directories(), [B, C]);
    roots.remove([B]);
    roots.remove(std::iter::empty::<&str>());
    assert_eq!(roots.directories(), [C]);
}

#[test]
fn removing_duplicate_paths_and_file_uris_is_idempotent() {
    let mut roots = configured();
    roots.remove(["file:///a/b/c", A, B, B]);
    assert_eq!(roots.directories(), [C]);
}

#[test]
fn removing_an_unrelated_directory_changes_no_members() {
    let mut roots = configured();
    roots.remove(["/x/y/z"]);
    assert_eq!(roots.directories(), [A, B, C]);
}

#[test]
fn mutations_invalidate_prior_local_and_nonlocal_classifications() {
    let mut roots = FlutterInspectorProjectRoots::default();
    let app = "file:///repo/app/lib/main.dart";
    let framework = "file:///repo/flutter/packages/flutter/src/text.dart";
    let other = "file:///repo/other/src/widget.dart";
    assert!(roots.is_local(app));
    assert!(!roots.is_local(framework));
    roots.remove(["/irrelevant"]);
    assert!(roots.is_local(app));
    roots.reset();
    assert!(!roots.is_local(app));
    assert!(!roots.is_local(other));
    roots.add(["/irrelevant", "file:///repo/app"]);
    assert!(roots.is_local(app));
    assert!(!roots.is_local(framework));
    assert!(!roots.is_local(other));

    // Flutter uses a literal path prefix, not an ancestry permission check.
    assert!(roots.is_local("file:///repo/app2/lib/model.dart"));
    roots.add(["/repo/other"]);
    assert!(roots.is_local(other));
    roots.remove(["/repo/app"]);
    assert!(!roots.is_local(app));
    assert!(roots.is_local(other));
}

#[test]
fn diagnostic_paths_match_pinned_dart_uri_paths_for_authored_edge_cases() {
    for (input, expected) in [
        ("/a/b/c", "/a/b/c"),
        ("file://localhost/a/b/c", "/a/b/c"),
        ("/a/b%20c", "/a/b%20c"),
        ("/a/b c", "/a/b%20c"),
        ("/a/b%2fc", "/a/b%2Fc"),
        ("/a/%7E", "/a/~"),
        ("/a/é", "/a/%C3%A9"),
        ("/a/b/../c/", "/a/c/"),
        ("../../a/b", "../../a/b"),
        ("./lib/main.dart", "lib/main.dart"),
        ("src//widget.dart", "src//widget.dart"),
        ("file:///C:/a/b", "/C:/a/b"),
        (r"C:\a\b", "/a/b"),
        ("package:app/lib/main.dart", "app/lib/main.dart"),
        ("https://example.example/dir?q=a#b", "/dir"),
        ("relative.dart?test=1#part", "relative.dart"),
        ("//host/path", "/path"),
        ("", ""),
        (".", "./"),
        ("..", "../"),
        ("a/..", "./"),
        ("a/.", "a/"),
        ("../a/..", "../"),
        ("/a//../b", "/a/b"),
        ("/a/%2e%2e/z", "/z"),
        ("file://localhost", "/"),
        ("file:relative", "/relative"),
        ("https://example.example", ""),
        ("//host", ""),
        ("/a/[b]{c}", "/a/%5Bb%5D%7Bc%7D"),
        ("/a/%ZZ", "/a/%25ZZ"),
        ("///path", "/path"),
        (r"a\b", "a/b"),
        (r"\\host\folder\a", "/folder/a"),
        ("file:../foo", "/foo"),
    ] {
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.add([input]);
        assert_eq!(roots.directories(), [expected], "URI {input:?}");
    }
}

#[cfg(not(feature = "devtools"))]
#[test]
fn source_tracking_is_a_no_op_without_devtools() {
    use incular_widgets::{Text, Widget, internal::WidgetTree};

    let widget =
        Widget::from(Text::new("target").text_direction(incular_config::TextDirection::Ltr))
            .track_inspector_source();
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.add([file!().rsplit_once('/').unwrap().0]);
    assert!(!roots.is_widget_local(&widget));
    let mut tree = WidgetTree::new();
    let id = tree.mount(widget).unwrap();
    assert!(!tree.is_element_local_creation(id, &roots));
}

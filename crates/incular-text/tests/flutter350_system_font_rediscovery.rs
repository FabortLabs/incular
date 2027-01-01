use std::sync::Arc;

use incular_text::{TextAlign, TextEngine, TextStyle, register_application_font_as};

const INTER: &[u8] = include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf");

#[test]
fn queued_notifications_rebuild_once_and_preserve_local_and_application_faces() {
    let mut engine = TextEngine::new();
    let mut local_bytes = INTER.to_vec();
    local_bytes.extend_from_slice(b"local font");
    let mut app_bytes = INTER.to_vec();
    app_bytes.extend_from_slice(b"application font");
    assert!(engine.register_font_bytes_as("test local alias", local_bytes.clone()));
    register_application_font_as("test application alias", app_bytes.clone());

    let local = TextStyle::new().font_family("test local alias");
    let application = TextStyle::new().font_family("test application alias");
    let layout = |engine: &mut TextEngine, style: &TextStyle| {
        engine.layout("typed text", style, None, TextAlign::Start)
    };
    let old_local = layout(&mut engine, &local);
    let old_app = layout(&mut engine, &application);
    let original_generation = engine.font_database_generation();
    TextEngine::notify_system_fonts_changed();
    TextEngine::notify_system_fonts_changed();

    assert!(engine.has_pending_system_fonts());
    assert_eq!(engine.font_database_generation(), original_generation);
    assert!(Arc::ptr_eq(&old_local, &layout(&mut engine, &local)));

    assert!(engine.sync_system_fonts());
    assert!(!engine.has_pending_system_fonts());
    assert!(!engine.sync_system_fonts());
    assert_eq!(engine.font_database_generation(), original_generation + 1);
    for (old, style, bytes) in [
        (old_local, local, local_bytes),
        (old_app, application, app_bytes),
    ] {
        let new = layout(&mut engine, &style);
        assert!(!Arc::ptr_eq(&old, &new));
        assert_eq!(old.metrics, new.metrics);
        assert_eq!(old.lines[0].runs[0].font.bytes().as_ref(), bytes);
        assert_eq!(new.lines[0].runs[0].font.bytes().as_ref(), bytes);
    }
}

#[test]
fn engines_without_system_discovery_ignore_a_host_notice() {
    let mut engine = TextEngine::with_system_fonts(false);
    let original_generation = engine.font_database_generation();
    TextEngine::notify_system_fonts_changed();
    assert!(!engine.has_pending_system_fonts());
    assert!(!engine.sync_system_fonts());
    assert_eq!(engine.font_database_generation(), original_generation);
}

#[test]
fn a_font_notice_before_the_first_text_loses_nothing() {
    let mut engine = TextEngine::new();
    // The fonts asked for by the first engine may still be loading.
    TextEngine::notify_system_fonts_changed();
    let bytes = INTER.to_vec();
    assert!(engine.register_font_bytes_as("early alias", bytes));
    let style = TextStyle::new().font_family("early alias");
    let width = |engine: &mut TextEngine| {
        engine
            .layout("typed text", &style, None, TextAlign::Start)
            .metrics
            .size
            .width
    };
    let before = width(&mut engine);
    assert!(before > 0.);
    assert!(engine.sync_system_fonts());
    assert_eq!(width(&mut engine), before);
}

/// The bytes of the fonts that `text` is shaped in.
fn font_files(engine: &mut TextEngine, text: &str, style: &TextStyle) -> Vec<*const u8> {
    engine.layout(text, style, None, TextAlign::Start).lines[0]
        .runs
        .iter()
        .map(|run| run.font.bytes().as_ptr())
        .collect()
}

#[test]
fn engines_on_one_thread_read_a_platform_font_from_one_mapping() {
    // Some of these fall back to other fonts, where the platform has them.
    let texts = ["plain", "\u{5d0}\u{5d1}", "\u{4e2d}\u{6587}", "\u{1f389}"];
    let style = TextStyle::default();
    let files = |engine: &mut TextEngine| texts.map(|text| font_files(engine, text, &style));
    let mut first = TextEngine::new();
    let expected = files(&mut first);
    let mut second = TextEngine::new();
    assert_eq!(files(&mut second), expected);

    // They stay the same while any engine holds them.
    drop(first);
    assert_eq!(files(&mut TextEngine::new()), expected);

    // The other thread's engine opens its own and works on without this one's.
    std::thread::spawn(move || {
        assert!(!font_files(&mut TextEngine::new(), "plain", &TextStyle::default()).is_empty());
    })
    .join()
    .unwrap();
}

#[test]
fn a_font_that_comes_back_is_not_opened_again() {
    let mut engine = TextEngine::new();
    // A budget of nothing shapes every paragraph instead of keeping it.
    engine.set_cache_byte_budget(0);
    let regular = TextStyle::default();
    let bold = TextStyle::default().font_weight(incular_text::FontWeight::BOLD);
    let expected = font_files(&mut engine, "bold", &bold);
    for round in 0..3 {
        // Fontique forgets a file that this many paragraphs did not use.
        for index in 0..150 {
            font_files(&mut engine, &format!("regular {index}"), &regular);
        }
        assert_eq!(font_files(&mut engine, "bold", &bold), expected, "{round}");
    }
}

#[test]
fn a_font_notice_opens_the_files_again() {
    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let old = engine.layout("typed text", &style, None, TextAlign::Start);
    TextEngine::notify_system_fonts_changed();
    // An engine made now reads the new list; this one does after its sync.
    let new = font_files(&mut TextEngine::new(), "typed text", &style);
    assert!(engine.sync_system_fonts());
    let again = engine.layout("typed text", &style, None, TextAlign::Start);
    assert_eq!(old.metrics, again.metrics);
    assert_eq!(old.lines[0].glyphs, again.lines[0].glyphs);
    assert_eq!(new.len(), again.lines[0].runs.len());
}

//! The widget: what a growing text builds again, links, selection, semantics.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PointerPhase, Size,
};
use incular_markdown::{Block, Markdown, MarkdownDocument, MarkdownStyle};
use incular_platform::{
    MemoryClipboard, TransferFormat, TransferReadRequest,
    links::{self, LinkRequest},
};
use incular_runtime::{Runtime, Signal, TextShortcutPlatform};
use incular_semantics::CheckedState;
use incular_testing::TestApp;
use incular_text::TextStyle;
use incular_widgets::{
    Directionality, Padding, SelectableRegion, SelectionAreaController, Widget,
    internal::WidgetTree,
};

fn app(build: impl Fn() -> Widget + 'static) -> TestApp {
    TestApp::new(move |_| build())
        .size(400., 2_000.)
        .platform(TargetPlatform::Linux)
}

/// A document that counts the blocks it builds.
fn counting(markdown: Markdown, built: &Rc<Cell<usize>>) -> Widget {
    let built = built.clone();
    markdown
        .wrap(move |_, child| {
            built.set(built.get() + 1);
            child
        })
        .into()
}

fn paragraphs(count: usize) -> String {
    (0..count)
        .map(|index| format!("Paragraph {index}.\n\n"))
        .collect()
}

#[test]
fn a_piece_builds_only_the_last_block() {
    let document = MarkdownDocument::new();
    document.push(&paragraphs(50));
    document.push("The last");
    let built = Rc::new(Cell::new(0));
    let (shown, count) = (document.clone(), built.clone());
    let mut app = app(move || counting(Markdown::document(&shown), &count));
    app.settle();
    assert_eq!(built.replace(0), 51);
    document.push(" one");
    assert!(app.shows("The last one"));
    assert_eq!(built.replace(0), 1);
    document.push(" ends.\n\nAnd another.");
    assert!(app.shows("And another."));
    assert!(built.get() <= 2, "{}", built.get());
}

#[test]
fn a_longer_text_in_a_new_build_also_builds_only_the_last_block() {
    let text = Signal::new(paragraphs(50));
    let built = Rc::new(Cell::new(0));
    let (shown, count) = (text.clone(), built.clone());
    let mut app = app(move || counting(Markdown::new(shown.get()), &count));
    app.settle();
    assert_eq!(built.replace(0), 50);
    text.update(|text| text.push_str("Tail"));
    assert!(app.shows("Tail"));
    assert_eq!(built.replace(0), 1);
    text.set("Something else".to_owned());
    assert!(app.shows("Something else") && !app.shows("Tail"));
}

#[test]
fn a_long_code_block_lays_out_its_end_only() {
    let document = MarkdownDocument::new();
    document.push("```\n");
    for line in 0..100 {
        document.push(&format!("line {line}\n"));
    }
    let shown = document.clone();
    let mut app = app(move || Markdown::document(&shown).into());
    app.settle();
    // The first paragraphs of the block are whole and stay.
    assert!(app.shows(&lines(0..32)) && app.shows(&lines(96..100)));
    document.push("line 100");
    assert!(app.shows(&lines(0..32)) && app.shows(&lines(96..101)));
}

fn lines(range: std::ops::Range<usize>) -> String {
    range
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_tap_on_a_link_calls_the_newest_callback_or_opens_it() {
    let followed = Rc::new(RefCell::new(Vec::new()));
    let round = Signal::new(0);
    let (log, rounds) = (followed.clone(), round.clone());
    let mut app = app(move || {
        let (log, round) = (log.clone(), rounds.get());
        Markdown::new("[open](https://example.com/a)")
            .on_link(move |address| log.borrow_mut().push((round, address.to_owned())))
            .into()
    });
    app.tap("open");
    round.set(1);
    app.tap("open");
    assert_eq!(
        *followed.borrow(),
        [
            (0, "https://example.com/a".to_owned()),
            (1, "https://example.com/a".to_owned())
        ]
    );
}

#[test]
fn without_a_callback_the_system_opens_the_link() {
    let opened = Arc::new(Mutex::new(Vec::new()));
    let log = opened.clone();
    let _system = links::fake(move |request| {
        if let LinkRequest::Open { url, reply } = request {
            log.lock().expect("the log").push(url.to_string());
            reply.send(Ok(()));
        }
    });
    let mut app = app(|| Markdown::new("[mail](mailto:a@example.com) [bad](javascript:x)").into());
    app.tap("mail");
    app.tap(" bad");
    assert_eq!(*opened.lock().expect("the log"), ["mailto:a@example.com"]);
}

#[test]
fn a_selection_crosses_blocks_and_outlives_new_text() {
    let document = MarkdownDocument::new();
    document.push("# Title\n\nSome *text* here.\n\n- one\n- two\n\n```\na\n\nb\n```\n");
    let selection = SelectionAreaController::new();
    let (shown, controller) = (document.clone(), selection.clone());
    let mut app = app(move || {
        SelectableRegion::new(Markdown::document(&shown).selectable(false))
            .controller(controller.clone())
            .into()
    });
    let title = app.find("Title");
    app.tap_at(title.origin + Offset::new(5., 5.));
    app.press_with(Modifiers::CONTROL, Code::KeyA);
    let selected = selection.selected_text();
    assert_eq!(selected, "Title\nSome text here.\none\ntwo\na\n\nb");
    document.push("\nMore.");
    assert!(app.shows("More."));
    assert_eq!(selection.selected_text(), selected);
}

#[test]
fn the_widget_copies_its_text_by_itself() {
    let view = Directionality::new(TextDirection::Ltr, Markdown::new("Some text\n\nand more"));
    let mut runtime = Runtime::new(view.into()).expect("mount");
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.set_clipboard(Box::<MemoryClipboard>::default());
    runtime
        .run_frame(Constraints::tight(Size::new(400., 300.)))
        .expect("layout");
    let position = Offset::new(5., 5.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    for code in [Code::KeyA, Code::KeyC] {
        let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), code);
        event.modifiers = Modifiers::CONTROL;
        let _ = runtime.handle_input(InputEvent::Key(event));
    }
    let copied = runtime
        .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
        .expect("a copy");
    assert_eq!(
        copied.plain_text_value().expect("text").as_deref(),
        Some("Some text\nand more")
    );
}

#[test]
fn a_screen_reader_finds_headings_and_finished_tasks() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Markdown::new("## Title\n\n- [x] done\n- [ ] open"),
        )
        .into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(400., 300.)))
        .expect("layout");
    tree.update_semantics();
    let semantics = tree.semantics();
    let mut headings = Vec::new();
    let mut tasks = Vec::new();
    let mut next: Vec<_> = semantics.roots().iter().rev().copied().collect();
    while let Some(node) = next.pop().and_then(|id| semantics.node(id)) {
        headings.extend(node.state.heading_level);
        tasks.extend(node.state.checked);
        next.extend(node.children.iter().rev().copied());
    }
    assert_eq!(headings, [2]);
    assert_eq!(tasks, [CheckedState::Checked, CheckedState::Unchecked]);
}

#[test]
fn a_style_and_a_wrapper_change_how_blocks_look() {
    let plain = app(|| Markdown::new("# Title\n\ntext").into())
        .find("text")
        .origin;
    let styled = app(|| {
        Markdown::new("# Title\n\ntext")
            .style(MarkdownStyle {
                heading: TextStyle::new().line_height_absolute(80.),
                ..MarkdownStyle::default()
            })
            .into()
    })
    .find("text")
    .origin;
    assert!(styled.y > plain.y + 20., "{plain:?} {styled:?}");
    let wrapped = app(|| {
        Markdown::new("# Title\n\ntext")
            .wrap(|block, child| match block {
                Block::Heading { level: 1, .. } => Padding::all(50., child).into(),
                _ => child,
            })
            .into()
    })
    .find("text")
    .origin;
    assert!((wrapped.y - plain.y - 100.).abs() < 0.5);
}

#[test]
fn nothing_is_shown_for_an_empty_text() {
    let mut app = app(|| Markdown::new("").into());
    app.settle();
    assert!(!app.shows(""));
}

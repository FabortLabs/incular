//! Desktop screen readers walk text by character, word and line. Each update
//! here goes into the real `accesskit_consumer` tree, which answers them in
//! the platform adapters.

use accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
use accesskit_consumer::{
    Node, TextPosition as Position, TextRange as Range, Tree, TreeChangeHandler,
};
use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::SemanticAction;
use incular_text::{
    TextAffinity, TextEditingController, TextSelection, TextStyle, register_application_font_as,
};
use incular_widgets::{Directionality, EditableText, Padding, Widget};

const FAMILY: &str = "Text Ranges Ahem";
const SCALE: f64 = 2.;

struct Ignore;

impl TreeChangeHandler for Ignore {
    fn node_added(&mut self, _: &Node) {}
    fn node_updated(&mut self, _: &Node, _: &Node) {}
    fn focus_moved(&mut self, _: Option<&Node>, _: Option<&Node>) {}
    fn node_removed(&mut self, _: &Node) {}
}

/// Ten pixels for every character it has.
fn style() -> TextStyle {
    register_application_font_as(FAMILY, incular_tests::fonts::ahem());
    TextStyle::new()
        .font_family(FAMILY)
        .font_size(10.)
        .height(Some(1.))
}

fn field(controller: &TextEditingController) -> EditableText {
    EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .style(style())
        .autofocus(true)
}

/// A window with a screen reader in it.
struct Window {
    runtime: Runtime,
    projection: AccessKitProjection,
    reader: Tree,
    size: Size,
}

impl Window {
    fn new(widget: impl Into<Widget>, size: Size) -> Self {
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
        runtime.run_frame(Constraints::tight(size)).unwrap();
        let mut projection = AccessKitProjection::new();
        projection.activate();
        let tree = runtime.tree();
        let update = projection
            .sync_with_text(tree.semantics(), tree, SCALE)
            .unwrap();
        Self {
            reader: Tree::new(update.into_accesskit(), true),
            runtime,
            projection,
            size,
        }
    }

    /// Runs a frame and gives the values of the runs it published, and the
    /// roles of the other nodes.
    fn frame(&mut self) -> (Vec<String>, Vec<Role>) {
        self.runtime
            .run_frame(Constraints::tight(self.size))
            .unwrap();
        let tree = self.runtime.tree();
        let Some(update) = self
            .projection
            .sync_with_text(tree.semantics(), tree, SCALE)
        else {
            return Default::default();
        };
        let update = update.into_accesskit();
        let (runs, others): (Vec<_>, Vec<_>) = update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .partition(|node| node.role() == Role::TextRun);
        let published = (
            runs.iter()
                .map(|run| run.value().unwrap().to_owned())
                .collect(),
            others.iter().map(|node| node.role()).collect(),
        );
        self.reader.update_and_process_changes(update, &mut Ignore);
        published
    }

    /// The only node whose text can be read.
    fn text(&self) -> Node<'_> {
        fn find<'a>(node: Node<'a>, found: &mut Vec<Node<'a>>) {
            if node.supports_text_ranges() {
                found.push(node);
            }
            for child in node.children() {
                find(child, found);
            }
        }
        let mut found = Vec::new();
        find(self.reader.state().root(), &mut found);
        assert_eq!(found.len(), 1, "one text");
        found[0]
    }

    fn select(&mut self, from: usize, to: usize) -> SemanticAction {
        let request = {
            let text = self.text();
            let mut range = text
                .text_position_from_global_usv_index(from)
                .unwrap()
                .to_degenerate_range();
            range.set_end(text.text_position_from_global_usv_index(to).unwrap());
            let (target_node, target_tree) = self.reader.state().locate_node(text.id()).unwrap();
            ActionRequest {
                action: Action::SetTextSelection,
                target_tree,
                target_node,
                data: Some(ActionData::SetTextSelection(range.to_text_selection())),
            }
        };
        assert_eq!(request.target_tree, TreeId::ROOT);
        self.projection.translate_action(&request).unwrap().action
    }
}

fn walk<'a>(node: &Node<'a>, next: impl Fn(&Position<'a>) -> Position<'a>) -> Vec<String> {
    let mut parts = Vec::new();
    let mut at = node.document_start();
    while !at.is_document_end() {
        let to = next(&at);
        let mut range: Range<'a> = at.to_degenerate_range();
        range.set_end(to);
        parts.push(range.text());
        assert!(to > at, "the reader moves on");
        at = to;
    }
    parts
}

fn lines(node: &Node) -> Vec<String> {
    walk(node, Position::forward_to_line_end)
}

#[test]
fn a_wrapped_field_reads_by_line_word_and_character() {
    let controller = TextEditingController::with_text("one two, three\n\nfour ");
    let window = Window::new(field(&controller).max_lines(None), Size::new(95., 200.));
    let text = window.text();
    assert_eq!(text.role(), Role::MultilineTextInput);
    assert_eq!(text.document_range().text(), "one two, three\n\nfour ");
    assert_eq!(lines(&text), ["one two, ", "three\n", "\n", "four "]);
    assert_eq!(
        walk(&text, Position::forward_to_word_start),
        ["one ", "two", ", ", "three\n", "\n", "four "]
    );
    assert_eq!(
        walk(&text, Position::forward_to_paragraph_start),
        ["one two, three\n", "\n", "four "]
    );
    assert_eq!(walk(&text, Position::forward_to_character_start).len(), 21);
}

#[test]
fn characters_are_where_the_field_paints_them() {
    let controller = TextEditingController::with_text("one two three");
    let window = Window::new(
        Padding::all(7., field(&controller).max_lines(None)),
        Size::new(100., 200.),
    );
    let text = window.text();
    let root = window.runtime.focused_element().unwrap();
    for (index, _) in controller.text().char_indices() {
        let at = text.text_position_from_global_usv_index(index).unwrap();
        let mut range = at.to_degenerate_range();
        range.set_end(at.forward_to_character_end());
        let boxes = range.bounding_boxes();
        let caret = window
            .runtime
            .tree()
            .text_field_offset_rect(root, index, TextAffinity::Downstream)
            .unwrap();
        assert_eq!(
            (
                boxes[0].x0,
                boxes[0].y0,
                boxes[0].width(),
                boxes[0].height()
            ),
            (
                f64::from(caret.origin.x) * SCALE,
                f64::from(caret.origin.y) * SCALE,
                10. * SCALE,
                10. * SCALE,
            ),
            "character {index}"
        );
        // A tap of the reader finds the same character again.
        let middle = accesskit::Point::new(boxes[0].x0 + 5., boxes[0].y0 + 5.);
        assert_eq!(
            text.text_position_at_point(middle).to_global_usv_index(),
            index
        );
    }
}

#[test]
fn empty_lines_have_a_place() {
    for (value, expected) in [("", vec![""]), ("a\n", vec!["a\n", ""])] {
        let controller = TextEditingController::with_text(value);
        let window = Window::new(field(&controller).max_lines(None), Size::new(100., 100.));
        let text = window.text();
        let runs: Vec<_> = text
            .children()
            .flat_map(|container| container.children())
            .map(|run| run.data().value().unwrap().to_owned())
            .collect();
        assert_eq!(runs, expected);
        assert_eq!(text.document_range().text(), value);
        // A caret fits into the last of them.
        let last = text.document_end().inner_node().bounding_box().unwrap();
        assert_eq!(last.height(), 10. * SCALE);
        assert_eq!(last.y0, (runs.len() - 1) as f64 * 10. * SCALE);
    }
}

#[test]
fn both_directions_of_a_line_read_in_order() {
    let value = "ab \u{5d0}\u{5d1}\u{5d2} cd";
    let controller = TextEditingController::with_text(value);
    let window = Window::new(field(&controller), Size::new(300., 50.));
    let text = window.text();
    assert_eq!(text.document_range().text(), value);
    assert_eq!(lines(&text), [value]);
    let left = |index: usize| {
        let at = text.text_position_from_global_usv_index(index).unwrap();
        let mut range = at.to_degenerate_range();
        range.set_end(at.forward_to_character_end());
        range.bounding_boxes()[0].x0
    };
    assert!(left(0) < left(1) && left(1) < left(5));
    assert!(
        left(5) < left(4) && left(4) < left(3),
        "Hebrew runs leftwards"
    );
    assert!(left(3) < left(7));
    let directions: Vec<_> = text
        .children()
        .flat_map(|container| container.children())
        .map(|run| run.data().text_direction().unwrap())
        .collect();
    use accesskit::TextDirection::{LeftToRight, RightToLeft};
    assert_eq!(directions, [LeftToRight, RightToLeft, LeftToRight]);
}

#[test]
fn a_character_is_what_the_user_sees_as_one() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    let piled = format!("a{}", "\u{301}".repeat(200));
    let value = format!("e\u{301}{family}x{piled}y");
    let controller = TextEditingController::with_text(&value);
    let window = Window::new(field(&controller), Size::new(300., 50.));
    let text = window.text();
    assert_eq!(text.document_range().text(), value);
    let characters = walk(&text, Position::forward_to_character_start);
    assert_eq!(&characters[..3], ["e\u{301}", family, "x"]);
    assert_eq!(characters.last().unwrap(), "y");
}

#[test]
fn a_line_longer_than_a_run_stays_one_line() {
    let value = "word ".repeat(200);
    let controller = TextEditingController::with_text(&value);
    let window = Window::new(field(&controller), Size::new(300., 50.));
    let text = window.text();
    assert_eq!(lines(&text), [value.as_str()]);
    assert_eq!(walk(&text, Position::forward_to_word_start), ["word "; 200]);
}

#[test]
fn a_password_stays_in_the_application() {
    let controller = TextEditingController::with_text("secret");
    let window = Window::new(field(&controller).obscure_text(true), Size::new(300., 50.));
    fn check(node: Node) {
        assert!(!node.supports_text_ranges());
        assert!(node.data().value().is_none(), "{:?}", node.data());
        for child in node.children() {
            check(child);
        }
    }
    check(window.reader.state().root());
}

#[test]
fn an_edit_publishes_the_line_it_changed() {
    let controller = TextEditingController::with_text("one\ntwo\nthree\nfour");
    let mut window = Window::new(field(&controller).max_lines(None), Size::new(200., 200.));
    let runs = |window: &Window| -> Vec<_> {
        window
            .text()
            .children()
            .flat_map(|container| container.children())
            .map(|run| run.id())
            .collect()
    };
    let before = runs(&window);
    controller.set_text("one\ntwice\nthree\nfour");
    let (published, _) = window.frame();
    assert_eq!(published, ["twice\n"]);
    assert_eq!(runs(&window), before);

    // A new line moves the ones below it.
    controller.set_text("one\ntwice\nagain\nthree\nfour");
    let (published, _) = window.frame();
    assert_eq!(published, ["again\n", "three\n", "four"]);
    let after = runs(&window);
    assert_eq!(after[..2], before[..2]);
    assert_eq!(after[3..], before[2..]);

    controller.set_text("four");
    window.frame();
    assert_eq!(window.text().document_range().text(), "four");
    assert_eq!(runs(&window).len(), 1);
    assert_eq!(window.frame(), Default::default(), "nothing is new");
}

#[test]
fn scrolling_moves_the_text_and_not_its_lines() {
    let controller = TextEditingController::with_text("line\n".repeat(50));
    let mut window = Window::new(field(&controller).max_lines(None), Size::new(100., 60.));
    let element = window.runtime.focused_element().unwrap();
    let top = |window: &Window| {
        window
            .text()
            .document_start()
            .to_degenerate_range()
            .bounding_boxes()[0]
            .y0
    };
    let before = top(&window);
    assert!(
        window
            .runtime
            .tree_mut()
            .text_field_scroll_to_document_boundary(element, false)
            || window
                .runtime
                .tree_mut()
                .text_field_scroll_to_document_boundary(element, true)
    );
    let (runs, others) = window.frame();
    assert_eq!((runs.len(), others), (0, vec![Role::GenericContainer]));
    assert_ne!(top(&window), before);
}

#[test]
fn the_selection_goes_both_ways() {
    let value = "h\u{e9}llo wide\nworld";
    let controller = TextEditingController::with_text(value);
    controller.set_selection(TextSelection::new(1, 13));
    let mut window = Window::new(field(&controller).max_lines(None), Size::new(75., 200.));
    let selected = |window: &Window| window.text().text_selection().unwrap().text();
    assert_eq!(selected(&window), "\u{e9}llo wide\nw");

    let action = window.select(2, 13);
    assert_eq!(
        action,
        SemanticAction::SetSelection {
            base: 3,
            extent: 14
        }
    );
    let action = window.select(7, 7);
    assert_eq!(action, SemanticAction::SetSelection { base: 8, extent: 8 });

    controller.set_selection(TextSelection::new(value.len(), 12));
    window.frame();
    assert_eq!(selected(&window), "world");
    assert_eq!(
        window
            .text()
            .text_selection_focus()
            .unwrap()
            .to_global_usv_index(),
        11
    );
}

#[test]
fn text_is_readable_while_more_is_composed() {
    let controller = TextEditingController::with_text("one\ntwo");
    let mut window = Window::new(field(&controller).max_lines(None), Size::new(200., 200.));
    controller.set_preedit("abc", None);
    window.frame();
    assert_eq!(lines(&window.text()), ["one\n", "two"]);
}

#[test]
fn selectable_text_is_walked_too() {
    let mut window = Window::new(
        Widget::selectable_text_styled("one two three", style(), Default::default()),
        Size::new(75., 200.),
    );
    let text = window.text();
    assert_eq!(text.role(), Role::Label);
    assert_eq!(lines(&text), ["one two ", "three"]);
    assert!(text.text_selection().is_none());
    window.frame();
}

/// What a reader can learn about the runs of a text.
fn heard(window: &Window) -> Vec<String> {
    let text = window.text();
    let mut heard: Vec<_> = text
        .children()
        .flat_map(|container| container.children())
        .map(|run| {
            let data = run.data();
            format!(
                "{:?} {:?} {:?} {:?} {:?} {} {}",
                data.value(),
                run.bounding_box(),
                data.character_lengths(),
                data.character_positions(),
                data.word_starts(),
                data.previous_on_line().is_some(),
                data.next_on_line().is_some(),
            )
        })
        .collect();
    heard.push(format!(
        "{:?}",
        text.text_selection().map(|selection| (
            selection.start().to_global_usv_index(),
            selection.end().to_global_usv_index()
        ))
    ));
    heard
}

#[test]
fn many_edits_leave_what_a_new_reader_would_find() {
    let pieces = [
        "x",
        "\n",
        " ",
        "two words",
        "a\nb\n",
        "",
        "\u{5d0}\u{5d1}",
        "e\u{301}",
        "averylongwordthatbreaks",
        "\n\n",
    ];
    for by_paragraph in [false, true] {
        let controller = TextEditingController::with_text("one two three\nfour\n\nfive six seven");
        let widget = || {
            field(&controller)
                .max_lines(None)
                .paragraph_layout(by_paragraph)
        };
        let size = Size::new(85., 90.);
        let mut window = Window::new(widget(), size);
        let mut random = 7_usize;
        let mut next = |below: usize| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
            (random >> 8) % below
        };
        for step in 0..150 {
            let text = controller.text();
            let from = text.floor_char_boundary(next(text.len() + 1));
            let to = text.floor_char_boundary((from + next(6)).min(text.len()));
            let replacement = pieces[next(pieces.len())];
            controller.apply_delta(&incular_text::TextEditingDelta {
                range: incular_text::TextRange::new(from, to),
                replacement: replacement.into(),
                selection: Some(TextSelection::collapsed(from + replacement.len())),
                composing: None,
            });
            window.frame();
            assert_eq!(window.text().document_range().text(), controller.text());
            let mut fresh = AccessKitProjection::new();
            fresh.activate();
            let tree = window.runtime.tree();
            let update = fresh.sync_with_text(tree.semantics(), tree, SCALE).unwrap();
            let kept = heard(&window);
            let reader =
                std::mem::replace(&mut window.reader, Tree::new(update.into_accesskit(), true));
            assert_eq!(kept, heard(&window), "step {step}");
            window.reader = reader;
        }
    }
}

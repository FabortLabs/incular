//! Parsing, and a document that grows piece by piece.

use std::rc::Rc;

use incular_markdown::{Block, CellAlignment, Inline, MarkdownDocument};

fn blocks(text: &str) -> Vec<Rc<Block>> {
    let document = MarkdownDocument::new();
    document.push(text);
    document.blocks()
}

fn plain(text: &str) -> Inline {
    Inline {
        text: text.to_owned(),
        ..Inline::default()
    }
}

#[track_caller]
fn only_paragraph(text: &str) -> Vec<Inline> {
    match blocks(text).as_slice() {
        [block] => match &**block {
            Block::Paragraph(inlines) => inlines.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A document with every kind of block, and places where a later line changes
/// what an earlier one means.
const EVERYTHING: &str = "\
# Title with `code`

A paragraph with *emphasis*, **strong *both* text**, ~~struck~~ words
and a [link](https://example.com/a \"title\"), see https://example.com/b.
Two spaces  \nbreak the line.

Setext
======
Another
---

- one
- two
  continued

  with a paragraph
  1. nested
  2. list
     - [x] done
     - [ ] open

7. seven
8. eight
* bullets again

> quoted
lazy line
> > deeper
>
> ```rust
> fn quoted() {}
> ```

```rust,ignore
fn main() {

    println!(\"# not a heading\");
}
```
text right after
| a | b |
|:--|--:|
| 1 | **2** |
| 3 |

    indented code

    more

***
<div>
<b>html</b>
</div>

inline <i>html</i> &amp; an entity \\* escape
#not a heading
#
# trailing #

![a picture](https://example.com/p.png) [label] and [other][label]

[label]: https://example.com/label
[late]: <https://example.com/late>

The end is [late].
```
never closed
";

#[test]
fn any_way_to_stream_gives_what_the_whole_text_gives() {
    for size in [1, 2, 3, 7, 50, 333] {
        let document = MarkdownDocument::new();
        let mut end = 0;
        for piece in EVERYTHING.as_bytes().chunks(size) {
            document.push(std::str::from_utf8(piece).expect("the text is ASCII"));
            end += piece.len();
            assert_eq!(
                document.blocks(),
                blocks(&EVERYTHING[..end]),
                "after {:?}",
                &EVERYTHING[..end]
            );
        }
        assert_eq!(document.text(), EVERYTHING);
    }
}

#[test]
fn lines_in_any_order_stream_to_the_same_blocks() {
    let lines: Vec<&str> = EVERYTHING
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("[label]:") && !line.starts_with("[late]:"))
        .collect();
    // A small linear congruential generator keeps the orders reproducible.
    let mut state = 7_u64;
    for _ in 0..150 {
        let text: String = (0..14)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                lines[usize::try_from(state >> 33).expect("31 bits") % lines.len()]
            })
            .collect();
        let document = MarkdownDocument::new();
        for piece in text.as_bytes().chunks(5) {
            document.push(std::str::from_utf8(piece).expect("the text is ASCII"));
        }
        assert_eq!(document.blocks(), blocks(&text), "{text}");
    }
}

#[test]
fn a_piece_leaves_finished_blocks_alone() {
    let document = MarkdownDocument::new();
    for index in 0..100 {
        document.push(&format!("Paragraph {index}.\n\n"));
    }
    let before = document.blocks();
    document.push("One more.");
    let after = document.blocks();
    assert_eq!(after.len(), 101);
    for (index, (old, new)) in before.iter().zip(&after).take(99).enumerate() {
        assert!(Rc::ptr_eq(old, new), "block {index}");
    }
}

#[test]
fn a_text_that_goes_on_is_extended_and_another_one_replaces_it() {
    let document = MarkdownDocument::new();
    document.set("# One\n\nTwo\n\nThree");
    let first = document.blocks()[0].clone();
    document.set("# One\n\nTwo\n\nThree and four");
    assert!(Rc::ptr_eq(&first, &document.blocks()[0]));
    document.set("Other");
    assert_eq!(document.blocks(), blocks("Other"));
    document.clear();
    assert_eq!(document.blocks(), []);
    assert_eq!(document.text(), "");
}

#[test]
fn a_definition_that_comes_late_reaches_the_text_above() {
    let document = MarkdownDocument::new();
    document.push("See [the guide].\n\nMore text.\n\nEven more.\n\n");
    let linked = |document: &MarkdownDocument| match &*document.blocks()[0] {
        Block::Paragraph(text) => text.iter().find_map(|inline| inline.link.clone()),
        _ => None,
    };
    document.push("[The  Guide]: https://example.com/gu");
    assert_eq!(linked(&document), None, "the address is not whole yet");
    document.push("ide\n");
    assert_eq!(
        linked(&document).as_deref(),
        Some("https://example.com/guide")
    );
}

#[test]
fn only_web_and_mail_links_can_be_followed() {
    let link = |address: &str| {
        only_paragraph(&format!("[text](<{address}>)"))[0]
            .link
            .as_deref()
            .map(str::to_owned)
    };
    assert_eq!(link("https://a.b/c").as_deref(), Some("https://a.b/c"));
    assert_eq!(link("HTTP://a.b").as_deref(), Some("http://a.b/"));
    assert_eq!(link("mailto:a@b.c").as_deref(), Some("mailto:a@b.c"));
    for address in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        " javascript:alert(1)",
        "java&#10;script:alert(1)",
        "&#1;javascript:alert(1)",
        "data:text/html,hi",
        "file:///etc/passwd",
        "vbscript:x",
        "tel:123",
        "intent://x",
        "app:settings",
        "//example.com",
        "/local",
        "#part",
    ] {
        assert_eq!(link(address), None, "{address}");
    }
}

#[test]
fn bare_addresses_are_links_without_the_punctuation_after_them() {
    for (text, address) in [
        ("see https://a.b/c.", "https://a.b/c"),
        ("(https://a.b/c)", "https://a.b/c"),
        ("https://a.b/c_(d)!", "https://a.b/c_(d)"),
        ("http://a.b?x=1, then", "http://a.b?x=1"),
    ] {
        let inlines = only_paragraph(text);
        let link = inlines
            .iter()
            .find(|inline| inline.link.is_some())
            .unwrap_or_else(|| panic!("{text}"));
        assert_eq!(link.text, address);
        let whole: String = inlines.iter().map(|inline| inline.text.as_str()).collect();
        assert_eq!(whole, text);
    }
    for text in [
        "xhttps://a.b",
        "https://",
        "http is a word",
        "`https://a.b`",
    ] {
        let inlines = only_paragraph(text);
        assert!(inlines.iter().all(|inline| inline.link.is_none()), "{text}");
    }
}

#[test]
fn html_is_text_and_an_image_is_its_description() {
    assert_eq!(
        only_paragraph("a <b onclick=\"x()\">bold</b> word"),
        [plain("a <b onclick=\"x()\">bold</b> word")]
    );
    assert_eq!(
        only_paragraph("<script>\nalert(1)\n</script>\n"),
        [plain("<script>\nalert(1)\n</script>")]
    );
    let image = &only_paragraph("![a cat](https://a.b/cat.png)")[0];
    assert_eq!(image.text, "a cat");
    assert_eq!(image.link.as_deref(), Some("https://a.b/cat.png"));
}

#[test]
fn lists_and_tables_keep_their_structure() {
    let parsed = blocks("3. a\n4. b\n\n- [x] c\n\n  d\n- e\n\n|x|y|\n|:-:|--:|\n|1|\n");
    let Block::List(numbers) = &*parsed[0] else {
        panic!("{parsed:?}");
    };
    assert_eq!((numbers.start, numbers.is_tight), (Some(3), true));
    assert_eq!(numbers.items.len(), 2);
    let Block::List(tasks) = &*parsed[1] else {
        panic!("{parsed:?}");
    };
    assert_eq!((tasks.start, tasks.is_tight), (None, false));
    assert_eq!(tasks.items[0].checked, Some(true));
    assert_eq!(tasks.items[0].blocks.len(), 2);
    assert_eq!(tasks.items[1].checked, None);
    let Block::Table(table) = &*parsed[2] else {
        panic!("{parsed:?}");
    };
    assert_eq!(
        table.alignments,
        [CellAlignment::Center, CellAlignment::Right]
    );
    assert_eq!(table.header, [vec![plain("x")], vec![plain("y")]]);
    assert_eq!(table.rows, [[vec![plain("1")], vec![]]]);
}

#[test]
fn a_piece_may_end_within_a_character_of_the_screen() {
    let document = MarkdownDocument::new();
    for piece in ["Zażółć 👩", "\u{200d}", "👧 **gę", "ślą**"] {
        document.push(piece);
    }
    assert_eq!(document.blocks(), blocks("Zażółć 👩\u{200d}👧 **gęślą**"));
}

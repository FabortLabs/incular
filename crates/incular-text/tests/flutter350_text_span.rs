use incular_core::Size;
use incular_text::{
    InlineSpan, InlineSpanRef, InlineSpanSemanticsInformation, PlainTextOptions, TextAffinity,
    TextSpan, WidgetSpan,
};

#[test]
fn presentation_text_respects_placeholder_and_semantics_options_independently() {
    let defaults = PlainTextOptions::default();
    let abc = TextSpan::with_children("a", [TextSpan::new("b"), TextSpan::new("c")]);
    assert_eq!(abc.to_plain_text(defaults), "abc");
    let widget = || WidgetSpan::sized(10, Size::new(10., 10.));
    let with_widget = TextSpan::new("a")
        .child(TextSpan::new("b"))
        .child(widget())
        .child(TextSpan::new("c"));
    assert_eq!(with_widget.to_plain_text(defaults), "ab\u{fffc}c");
    let with_label = TextSpan::new("a")
        .child(TextSpan::new("b").semantics_label("foo"))
        .child(TextSpan::new("c"));
    assert_eq!(with_label.to_plain_text(defaults), "afooc");
    assert_eq!(
        with_label.to_plain_text(PlainTextOptions {
            include_semantics_labels: false,
            ..defaults
        }),
        "abc"
    );
    assert_eq!(with_label.plain_text(), "abc");
    assert_eq!(with_label.semantics_text().as_deref(), Some("afooc"));

    let combined = with_label.child(widget());
    assert_eq!(
        combined.to_plain_text(PlainTextOptions {
            include_placeholders: false,
            ..defaults
        }),
        "afooc"
    );
    assert_eq!(
        combined.to_plain_text(PlainTextOptions {
            include_semantics_labels: false,
            include_placeholders: false
        }),
        "abc"
    );
    assert_eq!(combined.plain_text(), "abc\u{fffc}");
}

fn positional_span(span: &TextSpan, offset: usize, affinity: TextAffinity) -> Option<&str> {
    match span.span_for_utf16_position(offset, affinity) {
        Some(InlineSpanRef::Text(text)) => Some(text.text.as_str()),
        Some(InlineSpanRef::Widget(_)) => Some("\u{fffc}"),
        None => None,
    }
}

#[test]
fn positions_skip_empty_wrappers_and_count_an_inline_widget_once() {
    use TextAffinity::Downstream as Down;
    let text = TextSpan::empty()
        .child(TextSpan::empty().child(TextSpan::new("a")))
        .child(TextSpan::new("b"))
        .child(TextSpan::new("c"));
    for (offset, expected) in [Some("a"), Some("b"), Some("c"), None]
        .into_iter()
        .enumerate()
    {
        assert_eq!(positional_span(&text, offset, Down), expected);
    }
    let with_widget = TextSpan::new("a")
        .child(TextSpan::new("b"))
        .child(WidgetSpan::new(42))
        .child(TextSpan::new("c"));
    for (offset, expected) in ["a", "b", "\u{fffc}", "c"].into_iter().enumerate() {
        assert_eq!(positional_span(&with_widget, offset, Down), Some(expected));
    }
    assert!(matches!(
        with_widget.span_for_utf16_position(2, Down),
        Some(InlineSpanRef::Widget(span)) if span.id == 42
    ));
}

#[test]
fn utf16_affinity_crosses_text_and_widget_boundaries_without_counting_utf8_bytes() {
    use TextAffinity::{Downstream as Down, Upstream as Up};
    let text = TextSpan::new("a🦀")
        .child(WidgetSpan::new(12))
        .child(TextSpan::new("c"));
    for (position, affinity, expected) in [
        (0, Down, Some("a🦀")),
        (0, Up, None),
        (2, Down, Some("a🦀")),
        (2, Up, Some("a🦀")),
        (3, Down, Some("\u{fffc}")),
        (3, Up, Some("a🦀")),
        (4, Down, Some("c")),
        (4, Up, None),
        (5, Down, None),
        (5, Up, Some("c")),
    ] {
        assert_eq!(positional_span(&text, position, affinity), expected);
    }
}

#[test]
fn semantics_records_preserve_literal_text_label_identifier_and_placeholder_order() {
    let span = TextSpan::new("aaa")
        .semantics_label("bbb")
        .semantics_identifier("ccc");
    let item = InlineSpanSemanticsInformation {
        text: "aaa",
        semantics_label: Some("bbb"),
        semantics_identifier: Some("ccc"),
        gesture: None,
        is_placeholder: false,
        locale: None,
        spell_out: false,
    };
    assert_eq!(span.semantics_information(), [item]);
    let combined = TextSpan::empty()
        .child(span)
        .child(WidgetSpan::new(1))
        .child(TextSpan::new("d"));
    assert_eq!(
        combined.semantics_information(),
        [
            item,
            InlineSpanSemanticsInformation {
                text: "\u{fffc}",
                semantics_label: None,
                semantics_identifier: None,
                gesture: None,
                is_placeholder: true,
                locale: None,
                spell_out: false,
            },
            InlineSpanSemanticsInformation {
                text: "d",
                semantics_label: None,
                semantics_identifier: None,
                gesture: None,
                is_placeholder: false,
                locale: None,
                spell_out: false,
            },
        ]
    );
}

fn child_names(root: &TextSpan) -> Vec<&str> {
    let mut texts = Vec::new();
    assert!(root.visit_direct_children(|span| {
        if let InlineSpan::Text(span) = span {
            texts.push(span.text.as_str());
        }
        true
    }));
    texts
}

fn preorder_index(root: &TextSpan, target: &TextSpan, cursor: &mut usize) -> bool {
    if std::ptr::eq(root, target) {
        return false;
    }
    *cursor += 1;
    root.visit_direct_children(|span| match span {
        InlineSpan::Text(span) => preorder_index(span, target, cursor),
        InlineSpan::Widget(_) => true,
    })
}

#[test]
fn direct_visitation_preserves_order_and_can_stop_a_recursive_walk() {
    let root = TextSpan::empty()
        .child(
            TextSpan::empty()
                .child(TextSpan::new("leaf1"))
                .child(TextSpan::new("leaf2")),
        )
        .child(TextSpan::new("branch2"));
    let [InlineSpan::Text(branch1), InlineSpan::Text(branch2)] = &root.children[..] else {
        panic!("expected two children")
    };
    let [InlineSpan::Text(leaf1), InlineSpan::Text(leaf2)] = &branch1.children[..] else {
        panic!("expected two grandchildren")
    };
    assert_eq!(child_names(&root), ["", "branch2"]);
    assert_eq!(child_names(branch1), ["leaf1", "leaf2"]);
    for span in [branch2, leaf1, leaf2] {
        assert!(child_names(span).is_empty());
    }
    let find = |target| {
        let mut cursor = 0;
        (!preorder_index(&root, target, &mut cursor)).then_some(cursor)
    };
    assert_eq!(
        [&root, branch1, leaf1, leaf2, branch2].map(find),
        [Some(0), Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(find(&TextSpan::new("foobar")), None);
}

#[test]
fn pronunciation_properties_inherit_and_combining_offsets_follow_utf16_order() {
    use incular_config::Locale;
    use incular_text::{InlineSpanStringAttribute as Attribute, combine_inline_span_semantics};

    let spanish: Locale = "es-MX".parse().unwrap();
    let span = TextSpan::new("aaaaa")
        .spell_out(true)
        .child(TextSpan::new("yyyyy").locale(spanish.clone()))
        .child(
            TextSpan::new("xxxxx")
                .spell_out(false)
                .child(TextSpan::new("zzzzz"))
                .child(TextSpan::new("bbbbb").spell_out(true)),
        );
    let records = span.semantics_information();
    assert_eq!(records.len(), 5);
    let collect = |index: usize| records[index].string_attributes().collect::<Vec<_>>();
    assert_eq!(collect(0), [Attribute::SpellOut(0..5)]);
    assert_eq!(
        collect(1),
        [
            Attribute::SpellOut(0..5),
            Attribute::Locale {
                range: 0..5,
                locale: &spanish
            },
        ]
    );
    assert!(collect(2).is_empty());
    assert!(collect(3).is_empty());
    assert_eq!(collect(4), [Attribute::SpellOut(0..5)]);
    let combined = combine_inline_span_semantics(&records);
    let [single] = combined.as_slice() else {
        panic!("five adjacent spans should combine")
    };
    assert_eq!(single.text, "aaaaayyyyyxxxxxzzzzzbbbbb");
    assert_eq!(single.label, single.text);
    assert_eq!(
        single.string_attributes,
        [
            Attribute::SpellOut(0..5),
            Attribute::SpellOut(5..10),
            Attribute::Locale {
                range: 5..10,
                locale: &spanish
            },
            Attribute::SpellOut(20..25),
        ]
    );
}

#[test]
fn spoken_replacement_width_controls_ranges_and_isolated_fragments_reset_them() {
    use incular_config::Locale;
    use incular_text::{InlineSpanStringAttribute as Attribute, combine_inline_span_semantics};

    let english: Locale = "en".parse().unwrap();
    let span = TextSpan::new("a")
        .locale(english.clone())
        .spell_out(true)
        .child(TextSpan::new("b").semantics_label("🦀"))
        .child(WidgetSpan::new(2))
        .child(TextSpan::new("c").semantics_identifier("separate"))
        .child(TextSpan::new("d").spell_out(false));
    let records = span.semantics_information();
    let combined = combine_inline_span_semantics(&records);
    assert_eq!(combined.len(), 5);
    assert_eq!(combined[0].text, "ab");
    assert_eq!(combined[0].label, "a🦀");
    assert_eq!(
        combined[0].string_attributes,
        [
            Attribute::SpellOut(0..1),
            Attribute::Locale {
                range: 0..1,
                locale: &english
            },
            Attribute::SpellOut(1..3),
            Attribute::Locale {
                range: 1..3,
                locale: &english
            },
        ]
    );
    assert!(combined[1].is_placeholder);
    assert!(combined[1].string_attributes.is_empty());
    assert!(combined[2].text.is_empty());
    assert_eq!(combined[3].identifier, Some("separate"));
    assert_eq!(combined[3].string_attributes[0].range(), &(0..1));
    assert_eq!(combined[4].label, "d");
    assert_eq!(
        combined[4].string_attributes,
        [Attribute::Locale {
            range: 0..1,
            locale: &english
        }]
    );
}

#[test]
fn inline_widget_spans_occupy_one_utf16_unit_and_do_not_expose_speech_labels() {
    let widget = WidgetSpan::new(7);
    let placeholder = WidgetSpan::PLACEHOLDER_CODE_UNIT;
    assert_eq!(placeholder, 0xfffc);
    assert_eq!(
        [-1, 0, 1, 2].map(|i| widget.code_unit_at(i)),
        [None, Some(placeholder), None, None]
    );
    let reference = InlineSpan::from(TextSpan::new("AAA").child(widget).child(widget));
    assert_eq!(
        [-1, 0, 1, 2, 3, 4, 5].map(|i| reference.code_unit_at(i)),
        [
            None,
            Some(65),
            Some(65),
            Some(65),
            Some(placeholder),
            Some(placeholder),
            None
        ]
    );

    let unicode = TextSpan::new("🌙")
        .semantics_label("spoken in place of the moon")
        .child(TextSpan::new("").child(widget))
        .child(TextSpan::new("é").child(WidgetSpan::new(9)));
    assert_eq!(
        [-1, 0, 1, 2, 3, 4, 5].map(|i| unicode.code_unit_at(i)),
        [
            None,
            Some(0xd83c),
            Some(0xdf19),
            Some(placeholder),
            Some(0x00e9),
            Some(placeholder),
            None
        ]
    );
}

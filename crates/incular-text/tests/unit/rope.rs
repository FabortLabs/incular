use super::*;

fn check(root: &Rope) {
    match &root.0.kind {
        Kind::Leaf(s) => {
            assert!(s.len() <= BLOCK);
            assert_eq!(root.len(), s.len());
            assert_eq!(root.0.units, s.encode_utf16().count());
            assert_eq!(root.breaks(), s.matches('\n').count());
            assert_eq!(root.0.height, 1);
        }
        Kind::Branch(a, b) => {
            assert!(a.len() > 0 && b.len() > 0);
            assert!(a.0.height.abs_diff(b.0.height) <= 1);
            assert_eq!(root.0.height, 1 + a.0.height.max(b.0.height));
            assert_eq!(root.len(), a.len() + b.len());
            assert_eq!(root.0.units, a.0.units + b.0.units);
            assert_eq!(root.breaks(), a.breaks() + b.breaks());
            check(a);
            check(b);
        }
    }
}

#[test]
fn balanced_persistent_unicode_splices_and_break_indexes() {
    let mut flat = "x\r\nதமிழ் 👨‍👧🇮🇳e\u{301}\n".repeat(850);
    let mut root = Rope::new(&flat);
    let original = (root.clone(), flat.clone());
    let mut seed = 23_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize
    };
    for step in 0..5000 {
        let start = match step % 7 {
            0 => 0,
            1 => flat.len(),
            _ => flat.floor_char_boundary(next() % (flat.len() + 1)),
        };
        let end = flat.ceil_char_boundary(start + next() % 10);
        let insert = ["", "\r", "\n", "\r\n", "🇨🇦", "a\u{301}", "👩🏽‍💻", "தமிழ்"][next() % 8];
        let (edited, copied) = root.splice(start..end, insert);
        assert!(copied <= 2 * BLOCK + insert.len());
        flat.replace_range(start..end, insert);
        let edges = Source::Flat(&flat).edges(&root);
        assert_eq!(edges, Source::Tree(&edited).edges(&root));
        assert!(root.reconcile(&flat, edges).0.same(&edited));
        root = edited;
        assert_eq!(root.slice(0..root.len()), flat);
        assert_eq!(
            root.line_start(start),
            flat[..start].rfind('\n').map_or(0, |n| n + 1)
        );
        assert_eq!(
            root.line_end(start),
            flat[start..].find('\n').map_or(flat.len(), |n| n + start)
        );
        if step % 50 == 0 {
            check(&root);
        }
    }
    for i in 0..20_000 {
        let at = if i % 2 == 0 { 0 } else { root.len() };
        root = root.splice(at..at, "x").0;
    }
    check(&root);
    assert_eq!(original.0.slice(0..original.0.len()), original.1);
}

#[test]
fn snapshot_comparisons_follow_the_bytes_across_different_tree_shapes() {
    let mut text = "é🙂\nம\n".repeat(3_000);
    let mut root = Rope::new(&text);
    let mut edit = |at: usize, removed: usize, replacement: &str| {
        let start = text.floor_char_boundary(at);
        let end = text.ceil_char_boundary(start.saturating_add(removed));
        let (edited, _) = root.splice(start..end, replacement);
        let mut next = text.clone();
        next.replace_range(start..end, replacement);

        let prefix = text
            .bytes()
            .zip(next.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = text
            .bytes()
            .rev()
            .zip(next.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let expected = (prefix, suffix);
        assert_eq!(Source::Tree(&edited).edges(&root), expected);
        assert_eq!(Source::Tree(&root).edges(&edited), expected);
        assert_eq!(Source::Flat(&next).edges(&root), expected);
        assert_eq!(edited.same(&root), next == text);
        assert!(edited.same(&Rope::new(&next)));
        text = next;
        root = edited;
    };
    // The first change is inside a UTF-8 scalar. Repeated text can
    // share the entire shorter string at both ends.
    edit(0, 2, "ê");
    edit(0, 2, "é");
    edit(0, 0, "é🙂\nம\n");
    edit(BLOCK + 1, 7, &"abc\n".repeat(5_000));
    edit(2 * BLOCK - 1, 4 * BLOCK + 7, "👩🏽‍💻");
    edit(usize::MAX, 0, "\r\n");
    edit(0, usize::MAX, "");
    edit(0, 0, "");
}

#[test]
fn utf16_positions_agree_with_a_scan_of_the_text() {
    use crate::TextAffinity::{Downstream, Upstream};

    for (piece, pieces) in [("plain ascii ", 900), ("aé🙂தமிழ்\n", 700), ("🙂", 2_500)]
    {
        let text = piece.repeat(pieces);
        let root = Rope::new(&text);
        check(&root);
        assert_eq!(utf16_len(&text), text.encode_utf16().count());
        let mut units = 0;
        for (byte, scalar) in text.char_indices() {
            assert_eq!(root.units_before(byte), units);
            assert_eq!(root.project(units, Downstream), Some((byte, None)));
            if scalar.len_utf16() == 2 {
                let end = byte + 4;
                let cut = Some(crate::TextRange::new(byte, end));
                assert_eq!(root.project(units + 1, Downstream), Some((end, cut)));
                assert_eq!(root.project(units + 1, Upstream), Some((byte, cut)));
            }
            units += scalar.len_utf16();
        }
        assert_eq!(root.units_before(text.len()), units);
        assert_eq!(root.project(units, Downstream), Some((text.len(), None)));
        assert_eq!(root.project(units + 1, Downstream), None);
    }
}

#[test]
fn lines_read_in_order_are_those_of_the_text() {
    let long = "ம".repeat(BLOCK);
    for text in [
        String::new(),
        "\n".into(),
        "one\n\nthree\r\n".into(),
        "short\n".repeat(3 * BLOCK),
        format!("{long}\n{long}{long}\nend"),
    ] {
        let root = Rope::new(&text);
        let mut lines = Lines::new(&root);
        let mut start = 0;
        for line in text.split('\n') {
            assert_eq!(lines.from(start), line);
            start += line.len() + 1;
        }
        assert_eq!(start, text.len() + 1);
    }
}

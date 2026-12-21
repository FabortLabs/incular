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

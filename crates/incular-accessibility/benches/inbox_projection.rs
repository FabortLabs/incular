//! Initial and incremental publication of an inbox's accessibility tree.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_accessibility::*;
use incular_core::{ArenaId, Offset, Rect, Size};

fn node(label: &str, children: Vec<SemanticNodeId>) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::Button,
        label: Some(label.into()),
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::new(2.0, 3.0), Size::new(20.0, 10.0)),
        state: SemanticState::default(),
        actions: vec![],
        children,
    }
}

fn bench(c: &mut Criterion) {
    let mut tree = SemanticsTree::new();
    let leaves: Vec<_> = (0..10_000)
        .map(|i| tree.insert(node(&format!("message {i}"), vec![])))
        .collect();
    let root = tree.insert(node("inbox", leaves.clone()));
    tree.set_root(Some(root));
    c.bench_function("inbox/desktop_initial", |b| {
        b.iter(|| AccessKitProjection::new().sync(&tree, 1.).unwrap())
    });
    c.bench_function("inbox/mobile_initial", |b| {
        b.iter(|| MobileAccessibilityProjection::new().sync(&tree).unwrap())
    });
    let mut projection = AccessKitProjection::new();
    projection.sync(&tree, 1.).unwrap();
    c.bench_function("inbox/one_changed", |b| {
        b.iter(|| {
            let id = leaves[8500];
            let mut next = tree.node(id).unwrap().clone();
            next.state.selected = !next.state.selected;
            tree.update(id, next);
            std::hint::black_box(projection.sync(&tree, 1.).unwrap());
        })
    });
    c.bench_function("inbox/unchanged", |b| {
        b.iter(|| std::hint::black_box(projection.sync(&tree, 1.)))
    });
}

fn replacement(c: &mut Criterion) {
    // Replacing one message republishes its section, with a bounded child
    // list even as the rest of the inbox grows.
    let mut tree = SemanticsTree::new();
    let sections: Vec<_> = (0..100)
        .map(|_| {
            let rows = (0..100)
                .map(|_| tree.insert(node("message", vec![])))
                .collect();
            tree.insert(node("section", rows))
        })
        .collect();
    let section = sections[50];
    let root = tree.insert(node("inbox", sections));
    tree.set_root(Some(root));
    let replace = |tree: &mut SemanticsTree| {
        let mut parent = tree.node(section).unwrap().clone();
        tree.remove(parent.children[20]);
        parent.children[20] = tree.insert(node("incoming", vec![]));
        tree.update(section, parent);
    };
    let mut desktop = AccessKitProjection::new();
    desktop.sync(&tree, 1.).unwrap();
    c.bench_function("inbox/desktop_replace_row", |b| {
        b.iter(|| {
            replace(&mut tree);
            desktop.sync(&tree, 1.).unwrap()
        })
    });
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.sync(&tree).unwrap();
    c.bench_function("inbox/mobile_replace_row", |b| {
        b.iter(|| {
            replace(&mut tree);
            mobile.sync(&tree).unwrap()
        })
    });
}

fn scrolling(c: &mut Criterion) {
    let mut tree = SemanticsTree::new();
    let mut rows: Vec<_> = (0..512)
        .map(|_| tree.insert(node("message", vec![])))
        .collect();
    let root = tree.insert(node("inbox", rows.clone()));
    tree.set_root(Some(root));
    let mut desktop = AccessKitProjection::new();
    desktop.sync(&tree, 1.).unwrap();
    // After some rows have been recycled, native IDs no longer follow
    // arena order. Moving the viewport still updates every visible box.
    for row in rows.iter_mut().step_by(3) {
        tree.remove(*row);
        *row = tree.insert(node("new message", vec![]));
    }
    tree.update(root, node("inbox", rows.clone()));
    desktop.sync(&tree, 1.).unwrap();
    let mut offset = 0.;
    let mut scroll = |tree: &mut SemanticsTree| {
        offset = 1. - offset;
        for (i, &id) in rows.iter().enumerate() {
            let origin = Offset::new(0., i as f32 * 12. - offset);
            tree.update_geometry(id, Rect::from_origin_size(origin, Size::new(20., 10.)), &[]);
        }
    };
    c.bench_function("inbox/desktop_scroll", |b| {
        b.iter(|| {
            scroll(&mut tree);
            desktop.sync(&tree, 1.).unwrap()
        })
    });
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.sync(&tree).unwrap();
    c.bench_function("inbox/mobile_scroll", |b| {
        b.iter(|| {
            scroll(&mut tree);
            mobile.sync(&tree).unwrap()
        })
    });
}
criterion_group!(benches, bench, replacement, scrolling);
criterion_main!(benches);

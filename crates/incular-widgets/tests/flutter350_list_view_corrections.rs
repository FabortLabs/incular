//! ListView keeps retained row positions when mutations occur above the cache.
use std::time::Instant;

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Directionality, ListView, ScrollController, SizedBox, Text, TextDirection, Widget,
    internal::{ElementId, Key, WidgetTree},
};

const NORMAL: [(&str, f32); 6] = [
    ("1", 400.),
    ("2", 400.),
    ("3", 400.),
    ("4", 400.),
    ("5", 400.),
    ("6", 400.),
];
const SHRUNK: [(&str, f32); 6] = [
    ("1", 200.),
    ("2", 400.),
    ("3", 400.),
    ("4", 400.),
    ("5", 400.),
    ("6", 400.),
];

fn scene(controller: &ScrollController, cache: Option<f32>, rows: &[(&str, f32)]) -> Widget {
    let list = ListView::new(rows.iter().map(|&(label, height)| {
        // Only the text is keyed, for observation. Lazy row wrappers are
        // unkeyed and reconcile by index, as in the pinned ListView.
        SizedBox::new()
            .height(height)
            .child(Widget::from(Text::new(label)).with_key(Key::from(label)))
    }))
    .controller(controller.clone());
    let list = if let Some(extent) = cache {
        list.cache_extent(extent)
    } else {
        list
    };
    Directionality::new(TextDirection::Ltr, list).into()
}

struct Fixture {
    tree: WidgetTree,
    root: ElementId,
    controller: ScrollController,
    cache: Option<f32>,
}

impl Fixture {
    fn new(cache: Option<f32>, rows: &[(&str, f32)]) -> Self {
        let controller = ScrollController::new();
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(&controller, cache, rows)).unwrap();
        let mut f = Self {
            tree,
            root,
            controller,
            cache,
        };
        f.pump();
        f
    }

    fn pump(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        self.tree.update_compositor(Instant::now()).unwrap();
    }

    fn replace(&mut self, rows: &[(&str, f32)]) {
        self.tree
            .update(self.root, scene(&self.controller, self.cache, rows))
            .unwrap();
        self.pump();
    }

    fn jump(&mut self, pixels: f32) {
        self.controller.jump_to(pixels);
        self.pump();
    }

    fn visible_edges(&self, name: &str) -> Option<(f32, f32)> {
        let label = self.tree.element_with_key(&Key::from(name))?;
        let rect = self.tree.element_bounds(label)?;
        let bottom = rect.origin.y + rect.size.height;
        (rect.origin.y < 600. && bottom > 0.).then_some((rect.origin.y, bottom))
    }

    fn leading(&self, name: &str) -> Option<f32> {
        self.visible_edges(name).map(|(top, _)| top)
    }
}

#[test]
fn without_cache_shrinking_the_first_row_corrects_only_on_the_small_jump() {
    let mut f = Fixture::new(Some(0.), &NORMAL);
    f.jump(1000.);
    assert_eq!(f.leading("4"), Some(200.));
    f.replace(&SHRUNK);
    assert_eq!(f.controller.offset(), 1000.);
    assert_eq!(f.leading("4"), Some(200.));
    f.jump(300.);
    assert_eq!(f.controller.offset(), 300.);
    assert_eq!(f.leading("2"), Some(100.));
    f.jump(50.);
    assert_eq!(f.controller.offset(), 0.);
    assert_eq!(f.leading("2"), Some(200.));
}

#[test]
fn the_default_cache_encounters_the_smaller_first_row_one_jump_earlier() {
    let mut f = Fixture::new(None, &NORMAL);
    f.jump(1000.);
    assert_eq!(f.leading("4"), Some(200.));
    f.replace(&SHRUNK);
    assert_eq!(f.controller.offset(), 1000.);
    assert_eq!(f.leading("4"), Some(200.));
    f.jump(300.);
    assert_eq!(f.controller.offset(), 250.);
    assert_eq!(f.leading("2"), Some(-50.));
    f.jump(50.);
    assert_eq!(f.controller.offset(), 50.);
    assert_eq!(f.leading("2"), Some(150.));
}

#[test]
fn two_leading_insertions_rewind_twice_when_they_grow_offscreen() {
    let rows = [("0", 400.), ("1", 400.), ("2", 400.), ("3", 400.)];
    let mut f = Fixture::new(None, &rows);
    assert!(f.visible_edges("0").is_some());
    assert!(f.visible_edges("1").is_some());
    assert!(f.visible_edges("2").is_none());
    assert!(f.visible_edges("3").is_none());

    let with_front = |height| {
        [
            ("A", height),
            ("B", height),
            rows[0],
            rows[1],
            rows[2],
            rows[3],
        ]
    };
    f.replace(&with_front(10.));
    assert_eq!(f.visible_edges("A"), Some((0., 10.)));
    assert_eq!(f.visible_edges("B"), Some((10., 20.)));
    f.jump(1200.);
    assert!(f.visible_edges("A").is_none());
    assert!(f.visible_edges("B").is_none());

    f.replace(&with_front(200.));
    assert!(f.visible_edges("A").is_none());
    assert!(f.visible_edges("B").is_none());
    f.jump(0.);
    assert!(f.controller.offset() > 0.);
    assert_eq!(f.visible_edges("B"), Some((-180., 20.)));

    f.jump(0.);
    assert_eq!(f.visible_edges("A"), Some((0., 200.)));
    assert_eq!(f.visible_edges("B"), Some((200., 400.)));
}

#[test]
fn reconciliation_does_not_overwrite_new_uniform_declared_sizes() {
    let before = [("A", 100.), ("B", 100.), ("C", 100.)];
    let after = [("A", 225.), ("B", 225.), ("C", 225.)];
    let mut f = Fixture::new(None, &before);
    assert_eq!(f.visible_edges("B"), Some((100., 200.)));
    f.replace(&after);
    assert_eq!(f.visible_edges("A"), Some((0., 225.)));
    assert_eq!(f.visible_edges("B"), Some((225., 450.)));
    assert_eq!(f.visible_edges("C"), Some((450., 675.)));
}

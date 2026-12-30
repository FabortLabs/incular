//! What warmed frames may ask of the allocator: stable painting, hit tests,
//! scrolling and animations, next to the changes that do cost something.
//!
//! Every workload runs for [`FRAMES`] frames on a clock the test
//! owns, after enough frames that buffers have their final size. The tree also
//! has to show what a new tree in the same state shows, so work that is
//! skipped by mistake cannot pass as cheap. The counts cover the UI thread
//! only: no renderer runs, and drivers are not measured.
//!
//! When a change lowers a count, lower its budget too. When one raises it,
//! find out why before raising the budget.

use std::time::Duration;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_tests::alloc::{Budget, Spent, spent_during};
use incular_text::TextEngine;
use incular_widgets::extensions::{AnimateExt, AnimateRepeat};
use incular_widgets::internal::{ScrollController, Sliver, TranslationController, WidgetTree};
use incular_widgets::{
    Column, CustomScrollView, Directionality, GestureDetector, SingleChildScrollView, SliverList,
    Text, Widget,
};

/// Enough frames for buffers to reach their size, also the ones a frame hands
/// to the next.
const WARM: usize = 16;
const FRAMES: usize = 100;
const ROWS: usize = 40;

struct Scene {
    tree: WidgetTree,
    now: Instant,
}

impl Scene {
    fn new(root: Widget) -> Self {
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as("Inter", incular_tests::fonts::inter()));
        let mut tree = WidgetTree::with_text_engine(engine);
        tree.mount(Directionality::new(TextDirection::Ltr, root).into())
            .expect("mount");
        Self {
            tree,
            now: Instant::now(),
        }
    }

    fn frame(&mut self) -> DisplayList {
        self.now += Duration::from_millis(16);
        self.tree.tick_animations(self.now);
        self.tree
            .layout(Constraints::tight(Size::new(240., 320.)))
            .expect("layout");
        self.tree.update_compositor(self.now).expect("compositor");
        self.tree.paint()
    }

    /// Runs `step` before each frame and returns what the warmed ones spent.
    fn measure(&mut self, mut step: impl FnMut(&mut Self, usize)) -> Spent {
        for frame in 0..WARM {
            step(self, frame);
            self.frame();
        }
        spent_during(|| {
            for frame in WARM..WARM + FRAMES {
                step(self, frame);
                self.frame();
            }
        })
    }

    /// Compares the picture with the one of `other`, which reached the same
    /// state on a shorter way.
    #[track_caller]
    fn shows_the_same_as(&mut self, other: &mut Self) {
        let shown = drawn(&self.frame());
        assert!(!shown.is_empty(), "nothing is painted");
        assert_eq!(shown, drawn(&other.frame()));
    }
}

/// `command` without its place.
fn describe(command: &PaintCommand, place: Rect) -> String {
    format!("{command:?}").replace(&format!("{place:?}"), "")
}

/// What is drawn inside the clips and where on the page, in 64ths of a pixel.
/// How a tree nests its transforms depends on what it showed before.
fn drawn(list: &DisplayList) -> Vec<([i64; 4], String)> {
    let whole = Rect::from_origin_size(Offset::ZERO, Size::new(240., 320.));
    let (mut offsets, mut clips) = (vec![Offset::ZERO], vec![whole]);
    let mut out = Vec::new();
    for command in list.expanded().commands() {
        let (offset, clip) = (*offsets.last().unwrap(), *clips.last().unwrap());
        let place = |rect: Rect| Rect::from_origin_size(rect.origin + offset, rect.size);
        let (bounds, what) = match command {
            PaintCommand::PushTransform { transform } => {
                assert!(transform.is_translation());
                offsets.push(offset + transform.translation_offset());
                continue;
            }
            PaintCommand::PopTransform => {
                offsets.pop();
                continue;
            }
            PaintCommand::PushClip { rect } => {
                clips.push(clip.intersection(place(*rect)).unwrap_or(Rect::default()));
                continue;
            }
            PaintCommand::PopClip => {
                clips.pop();
                continue;
            }
            PaintCommand::Rect { rect, .. } => (place(*rect), describe(command, *rect)),
            PaintCommand::HardEdgeRect { rect, .. } => (place(*rect), describe(command, *rect)),
            PaintCommand::GlyphRun { run, color } => (
                place(Rect::from_origin_size(run.origin, Size::new(1., 1.))),
                format!("{} {color:?} {:?}", run.font_size, run.glyphs),
            ),
            other => panic!("{other:?} is not compared"),
        };
        if bounds.intersects(clip) {
            let Rect { origin, size } = bounds;
            let place = [origin.x, origin.y, size.width, size.height];
            out.push((place.map(|side| (side * 64.).round() as i64), what));
        }
    }
    out
}

#[track_caller]
fn hold(budget: Budget, work: &str, spent: Spent) {
    println!("{work}: {spent:?}");
    if let Err(over) = budget.check(work, spent) {
        panic!("{over}");
    }
}

/// `count` for each of the [`FRAMES`] frames.
const fn each_frame(calls: usize, requested: usize, moved: usize) -> Budget {
    Budget {
        calls: calls * FRAMES,
        requested: requested * FRAMES,
        moved: moved * FRAMES,
    }
}

/// With the DevTools feature, which applications turn on for debugging only, a
/// frame that moves layers notes why as text.
const MOVING: Budget = if cfg!(feature = "devtools") {
    each_frame(1, 50, 0)
} else {
    Budget::NOTHING
};
/// With it, a change also keeps traces and the reasons per element.
const CHANGING: Budget = if cfg!(feature = "devtools") {
    each_frame(19, 4_415, 1_008)
} else {
    each_frame(4, 504, 0)
};

fn bar(index: usize, color: Color) -> Widget {
    Widget::box_(Size::new(200., 8.), color).with_key(index as u64)
}

fn row(index: usize, color: Color) -> Widget {
    GestureDetector::new(Column::new([
        Widget::from(Text::new(format!("Row {index}"))),
        bar(index, color),
    ]))
    .on_tap(|| {})
    .into()
}

fn page(first: Widget) -> Widget {
    let rows = (1..ROWS).map(|index| row(index, Color::BLACK));
    SingleChildScrollView::new(Column::new(std::iter::once(first).chain(rows))).into()
}

fn list(controller: &ScrollController) -> Widget {
    let rows = SliverList::builder(10_000, |index| row(index, Color::BLACK));
    CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>])
        .controller(controller.clone())
        .into()
}

#[test]
fn an_unchanged_page() {
    let mut scene = Scene::new(page(row(0, Color::WHITE)));
    let spent = scene.measure(|_, _| {});
    scene.shows_the_same_as(&mut Scene::new(page(row(0, Color::WHITE))));
    hold(Budget::NOTHING, "an unchanged page", spent);
}

#[test]
fn hit_tests_on_an_unchanged_page() {
    let mut scene = Scene::new(page(row(0, Color::WHITE)));
    scene.frame();
    let point = |frame: usize| Offset::new(20., (frame % 30) as f32 * 10.);
    let expected: Vec<_> = (0..30)
        .map(|frame| scene.tree.pointer_hit_test(point(frame)))
        .collect();
    assert!(expected.iter().any(|hit| hit.target().is_some()));
    let spent = spent_during(|| {
        for frame in 0..FRAMES {
            let hit = scene.tree.pointer_hit_test(point(frame));
            assert!(hit == expected[frame % 30]);
        }
    });
    hold(Budget::NOTHING, "hit tests", spent);
}

#[test]
fn scrolling_over_rows_that_are_built() {
    let controller = ScrollController::new();
    let mut scene = Scene::new(list(&controller));
    scene.frame();
    let offset = |frame: usize| 1_000. + (frame % 2) as f32;
    let spent = scene.measure(|_, frame| {
        controller.jump_to(offset(frame));
    });
    // A list has to have measured the same rows to show the same.
    let fresh = ScrollController::new();
    let mut direct = Scene::new(list(&fresh));
    for frame in 0..2 {
        direct.frame();
        fresh.jump_to(offset(frame));
    }
    assert_eq!(fresh.offset(), controller.offset());
    scene.shows_the_same_as(&mut direct);
    hold(MOVING, "scrolling over built rows", spent);
}

#[test]
fn scrolling_to_new_rows() {
    let controller = ScrollController::new();
    let mut scene = Scene::new(list(&controller));
    scene.frame();
    let spent = scene.measure(|_, frame| {
        controller.jump_to(frame as f32 * 40.);
    });
    hold(each_frame(95, 33_000, 600), "scrolling to new rows", spent);
}

#[test]
fn a_moving_layer() {
    let controller = TranslationController::new();
    let root = |controller: &TranslationController| {
        page(Widget::translate(controller.clone(), row(0, Color::WHITE)))
    };
    let mut scene = Scene::new(root(&controller));
    let place = |frame: usize| Offset::new((frame % 7) as f32, 0.);
    let spent = scene.measure(|_, frame| {
        controller.set_offset(place(frame));
    });
    let fresh = TranslationController::new();
    fresh.set_offset(place(WARM + FRAMES - 1));
    scene.shows_the_same_as(&mut Scene::new(root(&fresh)));
    hold(MOVING, "a moving layer", spent);
}

#[test]
fn a_running_animation() {
    let sway = || {
        bar(0, Color::WHITE)
            .animate()
            .ms(500)
            .move_x(0., 24.)
            .repeat(AnimateRepeat::PingPong)
    };
    let mut scene = Scene::new(page(sway().into()));
    let place = |scene: &mut Scene| drawn(&scene.frame())[0].0;
    let before = place(&mut scene);
    let spent = scene.measure(|_, _| {});
    assert_ne!(place(&mut scene), before, "nothing moves");
    hold(MOVING, "a running animation", spent);
}

#[test]
fn a_color_that_changes() {
    let color = |frame: usize| Color::rgba((frame % 2) as u8 * 255, 0, 0, 255);
    let mut scene = Scene::new(page(row(0, color(0))));
    scene.frame();
    let changed = scene.tree.element_with_key(&0_u64.into()).expect("bar");
    let spent = scene.measure(|scene, frame| {
        scene
            .tree
            .update(changed, bar(0, color(frame)))
            .expect("update");
    });
    scene.shows_the_same_as(&mut Scene::new(page(row(0, color(WARM + FRAMES - 1)))));
    hold(CHANGING, "a color that changes", spent);
}

/// A copy of the frame's commands is the kind of work these tests keep out.
#[test]
fn a_copied_command_list_exceeds_the_budget_of_an_unchanged_page() {
    let mut scene = Scene::new(page(row(0, Color::WHITE)));
    let spent = scene.measure(|scene, _| {
        std::hint::black_box(scene.tree.paint().commands().to_vec());
    });
    let over = Budget::NOTHING
        .check("copying commands", spent)
        .expect_err("a copy is not free");
    assert!(
        over.contains("allocations") && over.contains("requested bytes"),
        "{over}"
    );
}

#[test]
fn a_growing_buffer_counts_what_it_moves() {
    let spent = spent_during(|| {
        let mut buffer = Vec::<u8>::with_capacity(100);
        buffer.push(1);
        buffer.reserve_exact(300);
        std::hint::black_box(&buffer);
    });
    assert_eq!(
        spent,
        Spent {
            calls: 2,
            requested: 401,
            moved: 100,
        }
    );
    let over = Budget {
        moved: 99,
        ..Budget {
            calls: 2,
            requested: 401,
            moved: 0,
        }
    }
    .check("growing", spent)
    .unwrap_err();
    assert_eq!(
        over,
        "growing is over its budget: 100 moved bytes (at most 99)"
    );
    assert!(Budget::NOTHING.check("nothing", Spent::default()).is_ok());
}

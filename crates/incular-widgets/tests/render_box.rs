//! Application render boxes: Flutter's `RenderBox` subclasses mounted by
//! `LeafRenderObjectWidget`, `SingleChildRenderObjectWidget` and
//! `MultiChildRenderObjectWidget`, plus the dry baseline group of
//! `rendering/cached_intrinsics_test.dart`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use incular_config::Constraints;
use incular_core::{Color, FlutterError, Offset, Rect, Size, Transform as CoreTransform};
use incular_rendering::{DisplayList, PaintCommand};
use incular_text::TextBaseline;
use incular_widgets::internal::{RenderKind, RenderObjectId, TreeError, WidgetTree};
use incular_widgets::{
    DryLayoutUnavailable, LeafRenderObjectWidget, MultiChildRenderObjectWidget, RenderBox,
    RenderBoxChildren, RenderBoxDryChildren, RenderBoxLayout, RenderObjectUpdate,
    RenderObjectWidget, SingleChildRenderObjectWidget, Widget,
};

const VIEW: Size = Size {
    width: 200.,
    height: 200.,
};

fn rects(list: &DisplayList) -> Vec<(Rect, Color)> {
    let mut transforms = vec![CoreTransform::IDENTITY];
    let mut out = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let current = *transforms.last().unwrap();
                transforms.push(current.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } => {
                out.push((
                    transforms.last().unwrap().transform_rect_bbox(*rect),
                    *color,
                ));
            }
            _ => {}
        }
    }
    out
}

/// A leaf box of a configured color that counts its creations and updates.
struct Swatch {
    color: Color,
    log: Rc<RefCell<Vec<&'static str>>>,
}

struct RenderSwatch {
    color: Color,
}

impl RenderBox for RenderSwatch {
    fn perform_layout(&mut self, constraints: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        constraints.constrain(Size::new(40., 30.))
    }

    fn paint(&self, size: Size) -> DisplayList {
        let mut list = DisplayList::default();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: self.color,
        });
        list
    }

    fn hit_test_self(&self, position: Offset, _: Size) -> bool {
        position.x < 20.
    }
}

impl RenderObjectWidget for Swatch {
    type RenderObject = RenderSwatch;

    fn create_render_object(&self) -> RenderSwatch {
        self.log.borrow_mut().push("create");
        RenderSwatch { color: self.color }
    }

    fn update_render_object(&self, render: &mut RenderSwatch) -> RenderObjectUpdate {
        self.log.borrow_mut().push("update");
        if render.color == self.color {
            return RenderObjectUpdate::None;
        }
        render.color = self.color;
        RenderObjectUpdate::Paint
    }
}

#[test]
fn leaf_render_object_is_created_once_then_updated_in_place() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let swatch = |color| -> Widget {
        LeafRenderObjectWidget::new(Swatch {
            color,
            log: log.clone(),
        })
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(swatch(Color::WHITE)).unwrap();
    tree.layout(Constraints::loose(VIEW)).unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.render_size(render), Some(Size::new(40., 30.)));
    assert_eq!(
        rects(&tree.paint()),
        [(
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 30.)),
            Color::WHITE
        )]
    );
    assert_eq!(*log.borrow(), ["create"]);

    // An unchanged configuration neither lays out nor repaints.
    let layouts = tree.diagnostics().layouts;
    tree.update(root, swatch(Color::WHITE)).unwrap();
    tree.layout(Constraints::loose(VIEW)).unwrap();
    assert_eq!(tree.diagnostics().layouts, layouts);

    // A new color repaints the same object without a relayout.
    let red = Color::rgba(255, 0, 0, 255);
    tree.update(root, swatch(red)).unwrap();
    tree.layout(Constraints::loose(VIEW)).unwrap();
    assert_eq!(tree.diagnostics().layouts, layouts);
    assert_eq!(
        rects(&tree.paint()),
        [(
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 30.)),
            red
        )]
    );
    assert_eq!(*log.borrow(), ["create", "update", "update"]);

    // hitTestSelf decides inside the box; outside it nothing is hit.
    assert_eq!(tree.hit_test(Offset::new(10., 10.)), Some(render));
    assert_eq!(tree.hit_test(Offset::new(30., 10.)), None);
}

/// Stacks its children vertically, centered, and reports the first child's
/// baseline, like a minimal `RenderListBody` with a background.
struct Column;

#[derive(Default)]
struct RenderColumn;

impl RenderBox for RenderColumn {
    fn perform_layout(
        &mut self,
        constraints: Constraints,
        children: &mut RenderBoxChildren<'_>,
    ) -> Size {
        let width = constraints.max_width();
        let mut y = 0.;
        for index in 0..children.len() {
            let size = children.layout_child(index, Constraints::new(0., width, 0., f32::INFINITY));
            children.position_child(index, Offset::new((width - size.width) / 2., y));
            y += size.height;
        }
        constraints.constrain(Size::new(width, y))
    }

    fn compute_dry_layout(
        &self,
        constraints: Constraints,
        children: &RenderBoxDryChildren<'_>,
    ) -> Result<Size, DryLayoutUnavailable> {
        let width = constraints.max_width();
        let height = (0..children.len())
            .map(|index| {
                children
                    .dry_layout(index, Constraints::new(0., width, 0., f32::INFINITY))
                    .height
            })
            .sum();
        Ok(constraints.constrain(Size::new(width, height)))
    }

    fn compute_max_intrinsic_height(&self, width: f32, children: &RenderBoxDryChildren<'_>) -> f32 {
        (0..children.len())
            .map(|index| children.max_intrinsic_height(index, width))
            .sum()
    }

    fn compute_distance_to_actual_baseline(
        &self,
        baseline: TextBaseline,
        layout: &RenderBoxLayout<'_>,
    ) -> Option<f32> {
        layout.first_child_baseline(baseline)
    }

    fn paint(&self, size: Size) -> DisplayList {
        let mut list = DisplayList::default();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: Color::BLACK,
        });
        list
    }
}

impl RenderObjectWidget for Column {
    type RenderObject = RenderColumn;

    fn create_render_object(&self) -> RenderColumn {
        RenderColumn
    }
}

#[test]
fn multi_child_render_object_lays_out_positions_and_paints_behind_its_children() {
    let white = Widget::box_(Size::new(20., 10.), Color::WHITE);
    let red = Widget::box_(Size::new(60., 30.), Color::rgba(255, 0, 0, 255));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(MultiChildRenderObjectWidget::new(Column, [white, red]).into())
        .unwrap();
    tree.layout(Constraints::loose(Size::new(100., 200.)))
        .unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.render_size(render), Some(Size::new(100., 40.)));
    assert_eq!(
        rects(&tree.paint()),
        [
            (
                Rect::from_origin_size(Offset::ZERO, Size::new(100., 40.)),
                Color::BLACK
            ),
            (
                Rect::from_origin_size(Offset::new(40., 0.), Size::new(20., 10.)),
                Color::WHITE
            ),
            (
                Rect::from_origin_size(Offset::new(20., 10.), Size::new(60., 30.)),
                Color::rgba(255, 0, 0, 255)
            ),
        ]
    );
    // Children hit first; the box itself does not hit (hitTestSelf false).
    let hit = tree.hit_test(Offset::new(45., 5.)).unwrap();
    assert!(matches!(
        tree.render_object_kind(hit),
        Some(RenderKind::Box { .. })
    ));
    assert_eq!(tree.hit_test(Offset::new(5., 5.)), None);
    // Dry layout and intrinsics ask the children without laying them out.
    assert_eq!(
        tree.dry_layout_size(render, Constraints::loose(Size::new(80., 200.))),
        Some(Size::new(80., 40.))
    );
    assert_eq!(tree.max_intrinsic_height(render, 100.), Some(40.));
}

#[test]
fn single_child_render_object_reports_its_childs_baseline_where_it_placed_it() {
    use incular_config::TextDirection;
    use incular_widgets::{Directionality, Text};

    let text = || -> Widget { Directionality::new(TextDirection::Ltr, Text::new("Ag")).into() };
    let baseline_of = |widget: Widget| {
        let mut tree = WidgetTree::new();
        let root = tree.mount(widget).unwrap();
        tree.layout(Constraints::loose(Size::new(100., 200.)))
            .unwrap();
        tree.baseline_for(tree.render_id(root).unwrap(), TextBaseline::Alphabetic)
    };
    let alone = baseline_of(text());
    assert!(alone.is_some());
    // The column places its only child at the top, so the baselines agree.
    assert_eq!(
        baseline_of(SingleChildRenderObjectWidget::new(Column, Some(text())).into()),
        alone
    );
}

/// Flutter's `RenderTestBox` from `cached_intrinsics_test.dart`: every
/// intrinsic query returns the next counter value.
struct Counting;

#[derive(Default)]
struct RenderCounting {
    value: Cell<f32>,
}

impl RenderCounting {
    fn next(&self) -> f32 {
        self.value.set(self.value.get() + 1.);
        self.value.get()
    }
}

impl RenderBox for RenderCounting {
    fn perform_layout(&mut self, constraints: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        constraints.biggest()
    }

    fn compute_min_intrinsic_width(&self, _: f32, _: &RenderBoxDryChildren<'_>) -> f32 {
        self.next()
    }

    fn compute_max_intrinsic_width(&self, _: f32, _: &RenderBoxDryChildren<'_>) -> f32 {
        self.next()
    }

    fn compute_min_intrinsic_height(&self, _: f32, _: &RenderBoxDryChildren<'_>) -> f32 {
        self.next()
    }

    fn compute_max_intrinsic_height(&self, _: f32, _: &RenderBoxDryChildren<'_>) -> f32 {
        self.next()
    }
}

impl RenderObjectWidget for Counting {
    type RenderObject = RenderCounting;

    fn create_render_object(&self) -> RenderCounting {
        RenderCounting::default()
    }
}

#[test]
fn intrinsics_cache() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(LeafRenderObjectWidget::new(Counting).into())
        .unwrap();
    let render = tree.render_id(root).unwrap();
    type Query = fn(&WidgetTree, RenderObjectId, f32) -> Option<f32>;
    let queries: [Query; 4] = [
        WidgetTree::min_intrinsic_width,
        WidgetTree::max_intrinsic_width,
        WidgetTree::min_intrinsic_height,
        WidgetTree::max_intrinsic_height,
    ];
    let mut expected = 0.;
    for query in queries {
        for extent in [0., 100., 200.] {
            expected += 1.;
            assert_eq!(query(&tree, render, extent), Some(expected));
        }
        for (offset, extent) in [0., 100., 200.].into_iter().enumerate() {
            assert_eq!(
                query(&tree, render, extent),
                Some(expected - 2. + offset as f32)
            );
        }
    }
    // Read them all again, backwards.
    for (index, query) in queries.into_iter().enumerate().rev() {
        for (offset, extent) in [0., 100., 200.].into_iter().enumerate().rev() {
            assert_eq!(
                query(&tree, render, extent),
                Some((index * 3 + offset + 1) as f32)
            );
        }
    }
}

/// Returns a configured size regardless of its constraints.
struct Fixed(Size);

struct RenderFixed(Size);

impl RenderBox for RenderFixed {
    fn perform_layout(&mut self, _: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        self.0
    }
}

impl RenderObjectWidget for Fixed {
    type RenderObject = RenderFixed;

    fn create_render_object(&self) -> RenderFixed {
        RenderFixed(self.0)
    }
}

/// Lays out none of its children.
struct Lazy;

struct RenderLazy;

impl RenderBox for RenderLazy {
    fn perform_layout(&mut self, constraints: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        constraints.smallest()
    }
}

impl RenderObjectWidget for Lazy {
    type RenderObject = RenderLazy;

    fn create_render_object(&self) -> RenderLazy {
        RenderLazy
    }
}

#[test]
fn a_size_outside_the_constraints_or_an_unlaid_child_is_a_layout_error() {
    let layout_error = |widget: Widget| {
        let mut tree = WidgetTree::new();
        tree.mount(widget).unwrap();
        tree.layout(Constraints::tight(Size::new(50., 50.)))
            .expect_err("invalid render box layout")
    };
    let error = layout_error(LeafRenderObjectWidget::new(Fixed(Size::new(10., 10.))).into());
    assert!(
        error
            .to_string()
            .contains("RenderFixed does not meet its constraints."),
        "{error}"
    );
    let error = layout_error(
        LeafRenderObjectWidget::new(Fixed(Size {
            width: f32::INFINITY,
            height: 50.,
        }))
        .into(),
    );
    assert!(
        error
            .to_string()
            .contains("RenderFixed object was given an infinite size during layout."),
        "{error}"
    );
    let error = layout_error(
        SingleChildRenderObjectWidget::new(Lazy, Some(Widget::box_(Size::ZERO, Color::WHITE)))
            .into(),
    );
    assert!(
        matches!(error.cause(), TreeError::InvalidWidgetConfiguration { reason, .. } if reason.contains("did not lay out child 0")),
        "{error}"
    );
}

/// Flutter's `RenderDryBaselineTestBox` and its siblings: the actual
/// baseline is half the laid-out height; the dry baseline is configurable.
#[derive(Clone)]
enum DryBaseline {
    /// `RenderDryBaselineTestBox`: half the biggest height, or an override.
    Override(Option<f32>),
    /// `RenderCannotComputeDryBaselineTestBox` while `shouldAssert`.
    Unavailable,
    /// `RenderCannotComputeDryBaselineTestBox` after `shouldAssert = false`.
    Null,
}

struct BaselineBox(DryBaseline);

struct RenderBaselineBox {
    dry: DryBaseline,
    height: f32,
}

impl RenderBox for RenderBaselineBox {
    fn perform_layout(&mut self, constraints: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        let size = constraints.biggest();
        self.height = size.height;
        size
    }

    fn compute_distance_to_actual_baseline(
        &self,
        _: TextBaseline,
        _: &RenderBoxLayout<'_>,
    ) -> Option<f32> {
        Some(self.height / 2.)
    }

    fn compute_dry_baseline(
        &self,
        constraints: Constraints,
        _: TextBaseline,
        _: &RenderBoxDryChildren<'_>,
    ) -> Result<Option<f32>, DryLayoutUnavailable> {
        match self.dry {
            DryBaseline::Override(value) => {
                Ok(Some(value.unwrap_or(constraints.biggest().height / 2.)))
            }
            DryBaseline::Unavailable => {
                Err(DryLayoutUnavailable::because("no dry baseline for you"))
            }
            DryBaseline::Null => Ok(None),
        }
    }
}

impl RenderObjectWidget for BaselineBox {
    type RenderObject = RenderBaselineBox;

    fn create_render_object(&self) -> RenderBaselineBox {
        RenderBaselineBox {
            dry: self.0.clone(),
            height: 0.,
        }
    }

    fn update_render_object(&self, render: &mut RenderBaselineBox) -> RenderObjectUpdate {
        render.dry = self.0.clone();
        RenderObjectUpdate::Layout
    }
}

fn baseline_box(dry: DryBaseline) -> Widget {
    LeafRenderObjectWidget::new(BaselineBox(dry)).into()
}

/// Lays `widget` out at the view size with Flutter's intrinsic checks on,
/// then relays `next` out, returning the errors reported by each frame.
fn reported(widget: Widget, next: Option<Widget>) -> (Vec<String>, Vec<String>) {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            let mut tree = WidgetTree::new();
            tree.set_debug_check_intrinsic_sizes(true);
            let root = tree.mount(widget).unwrap();
            tree.layout(Constraints::tight(VIEW)).unwrap();
            let first = reports.take();
            if let Some(next) = next {
                tree.update(root, next).unwrap();
                tree.layout(Constraints::tight(VIEW)).unwrap();
            }
            (first, reports.take())
        },
    )
}

/// A report with its line wrapping undone.
fn unwrapped(report: &str) -> String {
    report.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn asserts_when_a_render_box_cannot_compute_dry_baseline() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(baseline_box(DryBaseline::Unavailable)).unwrap();
    let incoming = Constraints::tight(VIEW);
    tree.layout(incoming).unwrap();
    let render = tree.render_id(root).unwrap();
    for constraints in [
        Constraints::new(0., f32::INFINITY, 0., f32::INFINITY),
        incoming,
    ] {
        // Still fails when the same constraints were queried before.
        for _ in 0..2 {
            let error = tree
                .try_dry_baseline(render, constraints, TextBaseline::Alphabetic)
                .expect_err("no dry baseline");
            let message = error.to_string();
            assert!(message.contains("no dry baseline for you"), "{message}");
            assert!(
                message.contains("The RenderBaselineBox class does not support dry layout."),
                "{message}"
            );
        }
    }
}

#[test]
fn catches_inconsistencies_between_compute_dry_baseline_and_compute_distance_to_actual_baseline() {
    let (first, second) = reported(
        baseline_box(DryBaseline::Override(None)),
        Some(baseline_box(DryBaseline::Override(Some(123.)))),
    );
    assert_eq!(first, Vec::<String>::new());
    assert_eq!(second.len(), 1, "{second:?}");
    let report = unwrapped(&second[0]);
    assert!(
        report.contains(
            "The TextBaseline.alphabetic location returned by RenderBaselineBox.computeDistanceToActualBaseline differs from the baseline location computed by computeDryBaseline."
        ),
        "{report}"
    );
    assert!(
        report.contains(
            "The computeDryBaseline method returned 123.0, while the computeDistanceToActualBaseline method returned 100.0."
        ),
        "{report}"
    );
}

#[test]
fn debug_baseline_checks_do_not_freak_out_when_dry_layout_is_unavailable() {
    let (first, second) = reported(
        baseline_box(DryBaseline::Unavailable),
        Some(baseline_box(DryBaseline::Null)),
    );
    assert_eq!(first, Vec::<String>::new());
    assert_eq!(second.len(), 1, "{second:?}");
    let report = unwrapped(&second[0]);
    assert!(
        report.contains("differs from the baseline location computed by computeDryBaseline"),
        "{report}"
    );
    assert!(
        report.contains(
            "The computeDryBaseline method returned null while the computeDistanceToActualBaseline returned a non-null TextBaseline.alphabetic of 100.0."
        ),
        "{report}"
    );
}

#[test]
fn intrinsic_checks_are_off_by_default() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            let mut tree = WidgetTree::new();
            tree.mount(baseline_box(DryBaseline::Override(Some(1.))))
                .unwrap();
            tree.layout(Constraints::tight(VIEW)).unwrap();
        },
    );
    assert!(reports.borrow().is_empty());
}

//! The `Svg` widget: size, place, colors, loading and semantics.

use std::sync::{Arc, Mutex};

use incular_animation::scheduler::run_one_scheduled_task;
use incular_assets::{AssetBundle, AssetError, AssetLoadCallback, MemoryAssetBundle};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Brush, PaintCommand};
use incular_semantics::SemanticRole;
use incular_widgets::{
    AlignmentGeometry, BoxFit, Center, DefaultAssetBundle, Directionality, IconTheme, SizedBox,
    Svg, SvgError, SvgLoadError, Widget,
    internal::{ElementId, WidgetTree},
};

/// 40 by 20, and every bit of it filled.
const FULL: &str = r#"<svg viewBox="0 0 40 20"><title>Flag</title><rect width="40" height="20" fill="currentColor"/></svg>"#;
/// The same with only its left half filled.
const LEFT: &str = r#"<svg viewBox="0 0 40 20"><rect width="20" height="20" fill="red"/></svg>"#;
const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn mount(widget: impl Into<Widget>) -> WidgetTree {
    mount_in(TextDirection::Ltr, widget)
}

/// In the middle of a window 200 wide and 100 high.
fn mount_in(direction: TextDirection, widget: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(direction, Center::new(widget)).into())
        .expect("mount");
    lay_out(&mut tree);
    tree
}

fn lay_out(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
}

/// Every filled shape as its bounds in the window and its color.
fn shapes(tree: &mut WidgetTree) -> Vec<(Rect, Color)> {
    let mut transforms = vec![Transform::IDENTITY];
    let mut shapes = Vec::new();
    for command in tree.paint().expanded().commands() {
        let transform = transforms[transforms.len() - 1];
        match command {
            PaintCommand::PushTransform { transform: own } => {
                transforms.push(transform.then(*own));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::FillPath {
                path,
                brush: Brush::Solid(color),
                ..
            } => {
                let bounds = path.tight_bounds().expect("a shape");
                shapes.push((transform.transform_rect_bbox(bounds), *color));
            }
            _ => {}
        }
    }
    shapes
}

fn assert_shape(widget: impl Into<Widget>, [x, y, width, height]: [f32; 4]) {
    assert_only_shape(&mut mount(widget), [x, y, width, height]);
}

fn assert_only_shape(tree: &mut WidgetTree, [x, y, width, height]: [f32; 4]) {
    let shapes = shapes(tree);
    let [(bounds, _)] = shapes[..] else {
        panic!("one shape, not {shapes:?}");
    };
    let sides = [
        (bounds.origin.x, x),
        (bounds.origin.y, y),
        (bounds.size.width, width),
        (bounds.size.height, height),
    ];
    assert!(
        sides
            .iter()
            .all(|(side, wanted)| (side - wanted).abs() < 0.01),
        "{bounds:?} != {:?}",
        [x, y, width, height]
    );
}

#[test]
fn a_picture_takes_its_own_size_and_keeps_its_proportions() {
    assert_shape(Svg::text(FULL), [80., 40., 40., 20.]);
    assert_shape(Svg::text(FULL).width(100.), [50., 25., 100., 50.]);
    assert_shape(Svg::text(FULL).height(50.), [50., 25., 100., 50.]);
    // Less where there isn't room, in proportion.
    assert_shape(Svg::text(FULL).height(1000.), [0., 0., 200., 100.]);
    let narrow = SizedBox::new().width(20.).height(100.);
    assert_shape(
        narrow.child(Center::new(Svg::text(FULL))),
        [90., 45., 20., 10.],
    );
}

#[test]
fn fit_and_alignment_place_a_picture_in_its_box() {
    // The box is 80 by 80 and starts at 60, 10.
    let svg = || Svg::text(FULL).size(80.);
    assert_shape(svg(), [60., 30., 80., 40.]);
    assert_shape(svg().fit(BoxFit::Fill), [60., 10., 80., 80.]);
    assert_shape(svg().fit(BoxFit::Cover), [20., 10., 160., 80.]);
    assert_shape(svg().fit(BoxFit::None), [80., 40., 40., 20.]);
    assert_shape(
        svg().alignment(AlignmentGeometry::TOP_LEFT),
        [60., 10., 80., 40.],
    );
}

#[test]
fn curves_are_prepared_for_the_size_on_screen() {
    let commands_scale = |side: f32| {
        let mut tree = mount(Svg::text(LEFT).width(side));
        let list = tree.paint();
        let shape = list
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::FillPath { path, .. } => path.tight_bounds(),
                _ => None,
            });
        shape.expect("a shape").size.width / 20.
    };
    // Never less than what shows, so that enlarging can't show facets.
    assert_eq!(commands_scale(40.), 1.);
    assert!(commands_scale(100.) >= 2.5 && commands_scale(100.) < 4.);
    // A window that grows a little keeps the shapes it has.
    assert_eq!(commands_scale(150.), commands_scale(155.));
}

#[test]
fn a_directional_picture_is_mirrored_in_right_to_left_text() {
    let svg = || Svg::text(LEFT);
    let left = [80., 40., 20., 20.];
    assert_only_shape(&mut mount_in(TextDirection::Rtl, svg()), left);
    let arrow = svg().match_text_direction(true);
    assert_only_shape(&mut mount(arrow.clone()), left);
    assert_only_shape(
        &mut mount_in(TextDirection::Rtl, arrow),
        [100., 40., 20., 20.],
    );
}

#[test]
fn a_mirrored_picture_stays_where_its_alignment_puts_it() {
    // The picture is 40 of 120 wide; its box starts at 40.
    let svg = |alignment| {
        Svg::text(LEFT)
            .width(120.)
            .height(20.)
            .alignment(alignment)
            .match_text_direction(true)
    };
    let mut rtl = |alignment, x| {
        assert_only_shape(
            &mut mount_in(TextDirection::Rtl, svg(alignment)),
            [x, 40., 20., 20.],
        );
    };
    rtl(AlignmentGeometry::CENTER_START, 140.);
    rtl(AlignmentGeometry::CENTER_END, 60.);
    rtl(AlignmentGeometry::TOP_LEFT, 60.);
    rtl(AlignmentGeometry::CENTER, 100.);
}

#[test]
fn an_endless_side_fills_the_room() {
    let svg = || Svg::text(FULL);
    assert_shape(svg().width(f32::INFINITY), [0., 0., 200., 100.]);
    assert_shape(svg().height(f32::INFINITY), [0., 0., 200., 100.]);
    let banner = svg().width(f32::INFINITY).height(50.).fit(BoxFit::Fill);
    assert_shape(banner, [0., 25., 200., 50.]);
    let column = SizedBox::new()
        .width(100.)
        .child(svg().width(f32::INFINITY));
    assert_shape(column, [50., 25., 100., 50.]);
}

#[test]
fn current_color_is_the_icon_color_unless_the_widget_says() {
    let color = |widget: Widget| shapes(&mut mount(widget))[0].1;
    assert_eq!(color(Svg::text(FULL).into()), Color::BLACK);
    let themed = |svg: Svg| IconTheme::new(svg).color(RED).opacity(0.5).into();
    assert_eq!(color(themed(Svg::text(FULL))), Color::rgba(255, 0, 0, 128));
    assert_eq!(color(themed(Svg::text(FULL).current_color(BLUE))), BLUE);
    // A file with colors of its own keeps them, except from a tint.
    assert_eq!(
        color(IconTheme::new(Svg::text(LEFT)).color(BLUE).into()),
        RED
    );
    assert_eq!(color(Svg::text(LEFT).color(BLUE).into()), BLUE);
}

fn images(tree: &mut WidgetTree) -> Vec<Option<String>> {
    tree.set_semantics_enabled(true);
    tree.update_semantics();
    tree.semantics()
        .iter()
        .filter(|(_, node)| node.role == SemanticRole::Image)
        .map(|(_, node)| node.label.as_deref().map(str::to_owned))
        .collect()
}

#[test]
fn the_title_describes_a_picture_unless_a_label_does() {
    let labels = |svg: Svg| images(&mut mount(svg));
    assert_eq!(labels(Svg::text(FULL)), [Some("Flag".into())]);
    assert_eq!(
        labels(Svg::text(FULL).label("Finland")),
        [Some("Finland".into())]
    );
    assert!(labels(Svg::text(FULL).label("")).is_empty());
    assert!(labels(Svg::text(LEFT)).is_empty());
}

#[test]
fn an_asset_in_memory_shows_at_once() {
    let bundle = Arc::new(MemoryAssetBundle::new().with("flag.svg", FULL.as_bytes().to_vec()));
    let svg = Svg::asset("flag.svg").placeholder(SizedBox::new().width(7.).height(7.));
    let mut tree = mount(DefaultAssetBundle::new(bundle, svg));
    assert_only_shape(&mut tree, [80., 40., 40., 20.]);
}

/// Holds every request until the test answers it.
#[derive(Clone, Default)]
struct SlowBundle(Arc<Mutex<Vec<AssetLoadCallback>>>);

impl AssetBundle for SlowBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        Err(AssetError::NotFound(key.into()))
    }

    fn load_async(&self, _key: &str, done: AssetLoadCallback) {
        self.0.lock().unwrap().push(done);
    }
}

fn wait_for(tree: &mut WidgetTree, slow: &SlowBundle, answer: Result<Arc<[u8]>, AssetError>) {
    let done = slow.0.lock().unwrap().pop().expect("a request");
    std::thread::spawn(move || done(answer)).join().unwrap();
    while run_one_scheduled_task() {}
    lay_out(tree);
}

fn key(name: &'static str) -> impl Fn(&WidgetTree) -> Option<ElementId> {
    move |tree| tree.element_with_key(&name.into())
}

#[test]
fn a_slow_asset_shows_its_placeholder_first() {
    let slow = SlowBundle::default();
    let placeholder = Widget::from(SizedBox::new().width(9.).height(9.)).with_key("wait");
    let svg = Svg::asset("flag.svg").placeholder(placeholder);
    let mut tree = mount(DefaultAssetBundle::new(Arc::new(slow.clone()), svg));
    while run_one_scheduled_task() {}
    assert!(key("wait")(&tree).is_some());
    wait_for(&mut tree, &slow, Ok(FULL.as_bytes().into()));
    assert!(key("wait")(&tree).is_none());
    assert_only_shape(&mut tree, [80., 40., 40., 20.]);
}

#[test]
fn a_widget_that_is_gone_ignores_its_asset() {
    let slow = SlowBundle::default();
    let tree = mount(DefaultAssetBundle::new(
        Arc::new(slow.clone()),
        Svg::asset("flag.svg"),
    ));
    drop(tree);
    let done = slow.0.lock().unwrap().pop().expect("a request");
    done(Ok(FULL.as_bytes().into()));
    while run_one_scheduled_task() {}
}

#[test]
fn errors_reach_the_builder() {
    let seen = |svg: Svg| {
        let errors = Arc::new(Mutex::new(Vec::new()));
        let kept = errors.clone();
        let svg = svg.on_error(move |_, error| {
            kept.lock().unwrap().push(error.clone());
            Widget::from(SizedBox::new()).with_key("sorry")
        });
        let bundle = MemoryAssetBundle::new().with("broken.svg", b"<svg>\xff".to_vec());
        let tree = mount(DefaultAssetBundle::new(Arc::new(bundle), svg));
        assert!(key("sorry")(&tree).is_some());
        let errors = errors.lock().unwrap();
        errors.last().expect("an error").clone()
    };
    assert!(matches!(
        seen(Svg::text("<svg>")),
        SvgLoadError::Picture(SvgError::Syntax { .. })
    ));
    assert_eq!(
        seen(Svg::asset("broken.svg")),
        SvgLoadError::Picture(SvgError::NotText)
    );
    assert!(matches!(
        seen(Svg::asset("missing.svg")),
        SvgLoadError::Asset(AssetError::NotFound(_))
    ));
}

#[test]
fn a_picture_that_changes_is_drawn_again() {
    let mut tree = mount(Svg::text(FULL));
    let root = tree.root().expect("a root");
    let update = |tree: &mut WidgetTree, svg: Svg| {
        tree.update(
            root,
            Directionality::new(TextDirection::Ltr, Center::new(svg)).into(),
        )
        .expect("update");
        lay_out(tree);
        shapes(tree)
    };
    assert_eq!(update(&mut tree, Svg::text(LEFT))[0].1, RED);
    assert_eq!(update(&mut tree, Svg::text(LEFT).color(BLUE))[0].1, BLUE);
    assert_eq!(
        update(&mut tree, Svg::text(LEFT).width(80.))[0].0,
        Rect::from_origin_size(Offset::new(60., 30.), Size::new(40., 40.))
    );
}

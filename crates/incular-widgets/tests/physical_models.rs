//! Flutter's `PhysicalShape` (`RenderPhysicalShape.paint`) and
//! `PhysicalModel` (`RenderPhysicalModel.paint`): the surface paints in its
//! color, casts its elevation shadow, and clips the child only when a clip
//! behavior is requested. Flutter's default clip behavior is `Clip.none`.

use std::sync::Arc;

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, PaintCommand, Path};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{BoxShape, PhysicalModel, PhysicalShape, SizedBox, Widget};

fn triangle() -> Arc<Path> {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::ZERO)
        .line_to(Offset::new(120., 0.))
        .line_to(Offset::new(60., 120.))
        .close();
    Arc::new(builder.build())
}

fn laid_out(widget: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::loose(Size::new(300., 300.)))
        .expect("layout");
    tree
}

fn has_command(tree: &mut WidgetTree, matches: impl Fn(&PaintCommand) -> bool) -> bool {
    tree.paint().expanded().commands().iter().any(matches)
}

fn white_fill_bounds(tree: &mut WidgetTree) -> Option<Rect> {
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::FillPath {
                path,
                brush: Brush::Solid(color),
                ..
            } if *color == Color::WHITE => path.bounds(),
            _ => None,
        })
}

#[test]
fn physical_shape_paints_its_path_and_does_not_clip_by_default() {
    let child = SizedBox::new().width(40.).height(40.);
    let mut tree = laid_out(PhysicalShape::new(triangle(), Color::WHITE, child).into());

    // The fill is the triangle's own outline, not the child's box.
    let bounds = white_fill_bounds(&mut tree).expect("the shape fills in white");
    assert_eq!(bounds.size, Size::new(120., 120.));
    assert!(
        !has_command(&mut tree, |command| matches!(
            command,
            PaintCommand::PushClipPath { .. }
        )),
        "Clip.none leaves the child unclipped"
    );
}

#[test]
fn physical_shape_clips_its_child_only_when_asked() {
    let child = SizedBox::new().width(40.).height(40.);
    let mut tree = laid_out(
        PhysicalShape::new(triangle(), Color::WHITE, child)
            .clip_behavior(Clip::AntiAlias)
            .into(),
    );
    assert!(has_command(&mut tree, |command| matches!(
        command,
        PaintCommand::PushClipPath { .. }
    )));
}

#[test]
fn physical_shape_elevation_casts_a_shadow() {
    let child = SizedBox::new().width(40.).height(40.);
    let flat = laid_out(PhysicalShape::new(triangle(), Color::WHITE, child.clone()).into());
    let raised = laid_out(
        PhysicalShape::new(triangle(), Color::WHITE, child)
            .elevation(8.)
            .into(),
    );
    assert!(
        raised.compositor_debug_tree().contains("DropShadow"),
        "elevation lowers through the drop-shadow effect"
    );
    assert!(
        !flat.compositor_debug_tree().contains("DropShadow"),
        "no elevation, no shadow"
    );
}

#[test]
fn physical_model_circle_shape_and_clip_follow_the_shape() {
    let child = SizedBox::new().width(60.).height(60.);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut rectangle = laid_out(PhysicalModel::new(blue, child.clone()).into());
    let mut circle = laid_out(
        PhysicalModel::new(blue, child)
            .shape(BoxShape::Circle)
            .into(),
    );
    assert!(has_command(&mut rectangle, |command| matches!(
        command, PaintCommand::RRect { brush: Brush::Solid(color), .. } if *color == blue
    )));
    assert!(has_command(&mut circle, |command| matches!(
        command, PaintCommand::FillPath { path, brush: Brush::Solid(color), fill_rule }
            if *color == blue && path.contains(Offset::new(30., 30.), *fill_rule)
                && !path.contains(Offset::new(1., 1.), *fill_rule)
    )));
    assert!(
        !has_command(&mut rectangle, |command| matches!(
            command,
            PaintCommand::PushClipPath { .. }
        )),
        "Clip.none leaves a model's child unclipped"
    );
}

#[test]
fn physical_model_clips_its_child_to_the_shape_when_asked() {
    let child = SizedBox::new().width(60.).height(60.);
    let clipped = laid_out(
        PhysicalModel::new(Color::rgba(0, 0, 255, 255), child)
            .shape(BoxShape::Circle)
            .clip_behavior(Clip::AntiAlias)
            .into(),
    );
    assert!(
        clipped.compositor_debug_tree().contains("ClipOval"),
        "a circular model clips its child with an oval clip"
    );
}

#[test]
fn a_path_clipper_keeps_rounded_and_oval_contours_instead_of_their_bounding_rectangles() {
    use incular_rendering::RRect;
    use incular_widgets::{ClipPath, ClipShape, CustomClipper};

    struct Outline(bool);
    impl CustomClipper for Outline {
        fn get_clip(&self, size: Size) -> ClipShape {
            let rect = Rect::from_origin_size(Offset::ZERO, size);
            if self.0 {
                ClipShape::Oval(rect)
            } else {
                ClipShape::RRect(RRect::uniform(rect, 9.))
            }
        }
    }

    let bounds = Size::new(80., 36.);
    for oval in [false, true] {
        let mut tree = laid_out(
            ClipPath::new(Path::builder().build(), Widget::box_(bounds, Color::BLACK))
                .custom_clipper(Outline(oval))
                .into(),
        );
        // The contour stays a rounded rectangle or an oval, never its
        // bounding rectangle; simple shapes keep their dedicated clips.
        let rect = Rect::from_origin_size(Offset::ZERO, bounds);
        let paint = tree.paint().expanded();
        let clip = paint.commands().iter().find_map(|command| match command {
            PaintCommand::PushClipRRect { rrect, .. } => {
                Some(Some(*rrect) == (!oval).then(|| RRect::uniform(rect, 9.)))
            }
            PaintCommand::PushClipOval { rect: clipped, .. } => Some(oval && *clipped == rect),
            PaintCommand::PushClipPath {
                path, fill_rule, ..
            } => Some(
                !path.contains(Offset::new(1., 1.), *fill_rule)
                    && path.contains(Offset::new(40., 18.), *fill_rule)
                    && path.contains(Offset::new(4., 4.), *fill_rule) == !oval,
            ),
            _ => None,
        });
        assert_eq!(clip, Some(true), "oval: {oval}");
        assert!(tree.hit_test(Offset::new(1., 1.)).is_none());
        assert!(tree.hit_test(Offset::new(40., 18.)).is_some());
    }
}

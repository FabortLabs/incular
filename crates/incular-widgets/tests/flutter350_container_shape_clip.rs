//! Container uses the decoration's actual clip path at the child's size.
use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, CornerRadii, FillRule, PaintCommand, Path};
use incular_widgets::{
    BoxDecoration, Container, Decoration, Directionality, FlutterLogoDecoration, ShapeBorder,
    ShapeDecoration, SizedBox, StadiumBorder, Widget, internal::WidgetTree,
};

const SIZE: Size = Size {
    width: 100.,
    height: 100.,
};
const CHILD: Color = Color::rgba(255, 235, 59, 128);

fn paint(deco: impl Into<Decoration>, clip: Clip, size: Size) -> incular_rendering::DisplayList {
    let mut tree = WidgetTree::new();
    let child = Container::builder()
        .decoration(deco)
        .clip_behavior(clip)
        .child(Widget::box_(size, CHILD))
        .width(size.width)
        .height(size.height)
        .build();
    tree.mount(Directionality::new(TextDirection::Rtl, child).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.paint().expanded()
}

fn clip_before_child(list: &incular_rendering::DisplayList) -> &PaintCommand {
    let commands = list.commands();
    let child = commands
        .iter()
        .position(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == CHILD))
        .expect("half-opacity child fill");
    let clips = |command: &PaintCommand| {
        matches!(
            command,
            PaintCommand::PushClip { .. }
                | PaintCommand::PushClipPath { .. }
                | PaintCommand::PushClipRRect { .. }
                | PaintCommand::PushClipOval { .. }
        )
    };
    let before = commands[..child]
        .iter()
        .rfind(|command| clips(command))
        .unwrap();
    assert!(
        commands[child + 1..]
            .iter()
            .any(|command| matches!(command, PaintCommand::PopClip)),
        "clip ends after the child"
    );
    before
}

fn path_for_child(list: &incular_rendering::DisplayList) -> &Path {
    let PaintCommand::PushClipPath { path, .. } = clip_before_child(list) else {
        panic!("a non-rectangular decoration must use its own path");
    };
    path
}

struct BottomStrip;

impl ShapeBorder for BottomStrip {
    fn outer_path(&self, rect: Rect) -> Path {
        let outline = Rect::from_origin_size(
            rect.origin + Offset::new(0., rect.size.height - 2.),
            Size::new(rect.size.width, 2.),
        );
        let mut path = Path::builder();
        path.rounded_rect(outline, CornerRadii::ZERO);
        path.build()
    }

    fn inner_path(&self, rect: Rect) -> Path {
        self.outer_path(rect)
    }

    fn paint(&self, _canvas: &mut Canvas, _rect: Rect) {}
}

#[test]
fn box_and_logo_decorations_use_the_exact_child_bounds() {
    for decoration in [
        Decoration::from(BoxDecoration::new()),
        Decoration::from(FlutterLogoDecoration::default()),
    ] {
        let list = paint(decoration, Clip::HardEdge, SIZE);
        let PaintCommand::PushClip { rect, .. } = clip_before_child(&list) else {
            panic!("this decoration should clip to its rectangular bounds");
        };
        assert_eq!(*rect, Rect::from_origin_size(Offset::ZERO, SIZE));
    }
}

#[test]
fn stadium_and_bottom_strip_clip_the_child_to_their_actual_outlines() {
    let stadium = paint(
        ShapeDecoration::new(StadiumBorder::default()),
        Clip::HardEdge,
        SIZE,
    );
    let path = path_for_child(&stadium);
    assert_eq!(
        path.bounds(),
        Some(Rect::from_origin_size(Offset::ZERO, SIZE))
    );
    assert!(path.contains(Offset::new(50., 50.), FillRule::NonZero));
    assert!(!path.contains(Offset::new(1., 1.), FillRule::NonZero));

    let strip = paint(
        ShapeDecoration::new(BottomStrip).color(Color::WHITE),
        Clip::HardEdge,
        SIZE,
    );
    let path = path_for_child(&strip);
    let bounds = Rect::from_origin_size(Offset::new(0., 98.), Size::new(100., 2.));
    assert_eq!(path.bounds(), Some(bounds));
    assert!(path.contains(Offset::new(50., 99.), FillRule::NonZero));
    assert!(!path.contains(Offset::new(50., 97.), FillRule::NonZero));
}

#[test]
fn a_shape_does_not_add_a_child_clip_or_border_without_asking() {
    let list = paint(
        ShapeDecoration::new(StadiumBorder::default()),
        Clip::None,
        SIZE,
    );
    assert!(list.commands().iter().all(|command| !matches!(
        command,
        PaintCommand::PushClipPath { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::Border { .. }
    )));
    let list = paint(
        ShapeDecoration::new(BottomStrip),
        Clip::HardEdge,
        Size::new(70., 60.),
    );
    assert_eq!(
        path_for_child(&list).bounds(),
        Some(Rect::from_origin_size(
            Offset::new(0., 58.),
            Size::new(70., 2.)
        )),
    );
}

#[test]
fn a_shape_foreground_paints_after_the_unclipped_child() {
    let mut tree = WidgetTree::new();
    let shade = Color::rgba(70, 27, 202, 255);
    let stack = Container::with_child(SizedBox::from_size(SIZE).child(Widget::box_(SIZE, CHILD)))
        .foreground_decoration(ShapeDecoration::new(BottomStrip).color(shade));
    tree.mount(stack.into()).unwrap();
    tree.layout(Constraints::tight(SIZE)).unwrap();
    let list = tree.paint().expanded();
    let child = list
        .commands()
        .iter()
        .position(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == CHILD))
        .unwrap();
    let foreground = list.commands().iter().position(|command|
        matches!(command, PaintCommand::FillPath { brush: incular_rendering::Brush::Solid(color), .. }
            if *color == shade)).unwrap();
    assert!(child < foreground);
}

#[test]
fn the_animated_container_preserves_its_shape_clip() {
    let scene = incular_widgets::AnimatedContainer::new(std::time::Duration::ZERO)
        .width(SIZE.width)
        .height(SIZE.height)
        .decoration(ShapeDecoration::new(StadiumBorder::default()))
        .clip_behavior(Clip::HardEdge)
        .child(Widget::box_(SIZE, CHILD));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Rtl, scene).into())
        .unwrap();
    tree.layout(Constraints::tight(SIZE)).unwrap();
    let list = tree.paint().expanded();
    let path = path_for_child(&list);
    assert!(path.contains(Offset::new(50., 50.), FillRule::NonZero));
    assert!(!path.contains(Offset::new(1., 1.), FillRule::NonZero));
}

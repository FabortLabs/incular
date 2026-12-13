use std::time::Duration;

use incular_animation::AnimationController;
use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, DecoratedBoxTransition, Decoration, DecorationPosition, FlutterLogoDecoration,
    FlutterLogoStyle, SizedBox, TweenAnimation, Widget,
};

const SIZE: Size = Size {
    width: 200.,
    height: 200.,
};
const BEAM: Color = Color::rgba(0x54, 0xc5, 0xf8, 0xff);

fn draw(runtime: &mut Runtime) -> DisplayList {
    runtime.run_frame(Constraints::tight(SIZE)).unwrap().0
}

fn draws_beam(list: &DisplayList) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command, PaintCommand::FillPath { brush: Brush::Solid(color), .. } if *color == BEAM
        )
    })
}

fn paint_decoration(
    decoration: FlutterLogoDecoration,
    position: DecorationPosition,
) -> DisplayList {
    let mut runtime =
        Runtime::new(decoration.decorate(Widget::box_(SIZE, Color::WHITE), position)).unwrap();
    draw(&mut runtime)
}

#[test]
fn logo_margin_moves_the_actual_path_and_respects_background_or_foreground_paint() {
    use DecorationPosition::{Background, Foreground};
    let logo = FlutterLogoDecoration::new().margin(EdgeInsets::all(20.));
    for (position, behind) in [(Background, true), (Foreground, false)] {
        let list = paint_decoration(logo, position);
        let art = list.expanded().commands().iter().position(|command| matches!(
            command, PaintCommand::FillPath { brush: Brush::Solid(color), .. } if *color == BEAM
        )).unwrap();
        let white = list
            .expanded()
            .commands()
            .iter()
            .position(|command| {
                matches!(
                    command, PaintCommand::Rect { color, .. } if *color == Color::WHITE
                )
            })
            .unwrap();
        assert_eq!(art < white, behind);
        let expected_x = 20. + 160. / 202. * 18.;
        assert!(
            list.expanded().commands()[..art]
                .iter()
                .any(|command| match command {
                    PaintCommand::PushTransform { transform } => {
                        let origin = transform.transform_point(Offset::ZERO);
                        (origin.x - expected_x).abs() < 0.001 && origin.y == 20.
                    }
                    _ => false,
                })
        );
    }
}

#[test]
fn interpolated_logo_repaints_with_group_opacity_and_no_stale_path_at_zero() {
    let last = FlutterLogoDecoration::new();
    let half = FlutterLogoDecoration::lerp_optional(None, Some(&last), 0.5).unwrap();
    let halfway = paint_decoration(*half, DecorationPosition::Foreground);
    assert!(draws_beam(&halfway));
    assert!(halfway.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::PushOpacity { alpha, .. } if *alpha == 128. / 255.
    )));
    let gone = FlutterLogoDecoration::lerp_optional(Some(&last), None, 1.).unwrap();
    let list = paint_decoration(*gone, DecorationPosition::Foreground);
    assert!(!draws_beam(&list));
}

#[test]
fn style_transitions_paint_the_word_mark_with_actual_clip_and_gradient_layers() {
    let start = FlutterLogoDecoration::new();
    for (style, stacked) in [
        (FlutterLogoStyle::Horizontal, false),
        (FlutterLogoStyle::Stacked, true),
    ] {
        let end = start.style(style);
        let value = FlutterLogoDecoration::lerp_optional(Some(&start), Some(&end), 0.4).unwrap();
        let list = paint_decoration(*value, DecorationPosition::Foreground);
        assert!(draws_beam(&list));
        assert!(
            list.expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
        );
        assert!(
            list.expanded()
                .commands()
                .iter()
                .any(|command| match command {
                    PaintCommand::PushShaderMask { .. } => stacked,
                    PaintCommand::PushClipPath { .. } => !stacked,
                    _ => false,
                })
        );
    }
}

#[test]
fn a_mixed_decoration_transition_replaces_the_logo_with_the_box_at_halfway() {
    let controller = AnimationController::new(Duration::from_millis(100));
    controller.set_value(0.25);
    let transition = DecoratedBoxTransition::new(
        TweenAnimation::new(
            controller.clone(),
            Decoration::from(FlutterLogoDecoration::new()),
            Decoration::from(BoxDecoration::new().color(Color::BLACK)),
        ),
        Widget::from(SizedBox::expand()).with_key("transition child"),
    );
    let mut runtime = Runtime::new(transition.into()).unwrap();
    assert!(draws_beam(&draw(&mut runtime)));
    let child = runtime
        .tree()
        .element_with_key(&"transition child".into())
        .unwrap();
    controller.set_value(0.5);
    let list = draw(&mut runtime);
    assert!(!draws_beam(&list));
    assert_eq!(
        runtime.tree().element_with_key(&"transition child".into()),
        Some(child)
    );
    assert!(
        list.expanded()
            .commands()
            .iter()
            .any(|command| match command {
                PaintCommand::Rect { color, .. }
                | PaintCommand::RRect {
                    brush: Brush::Solid(color),
                    ..
                } => *color == Color::BLACK,
                _ => false,
            })
    );
}

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_rendering::PaintCommand;
use incular_widgets::{Directionality, SizedBox, Widget, internal::WidgetTree};
use std::time::{Duration, Instant};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(widget: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, widget).into()
}
#[test]
fn default_android_glow_matches_white_alpha_after_a_deliberately_slow_drag() {
    use incular_config::TargetPlatform;
    use incular_rendering::Brush;
    use incular_widgets::{
        CustomScrollView, ScrollBehavior, ScrollConfiguration, ScrollController,
        ScrollNotificationType, Sliver, SliverToBoxAdapter,
    };

    let child = Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.))) as Box<dyn Sliver>;
    let mut tree = WidgetTree::new();
    let inputs = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let _record_inputs = controller.add_listener({
        let inputs = inputs.clone();
        move |event| {
            if event.kind == ScrollNotificationType::Overscroll {
                inputs
                    .borrow_mut()
                    .push((event.overscroll, event.metrics.viewport_dimension));
            }
            false
        }
    });
    tree.mount(scene(
        ScrollConfiguration::new(CustomScrollView::new([child]).controller(controller))
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
    ))
    .unwrap();
    let limits = Constraints::tight(WINDOW);
    tree.layout(limits).unwrap();
    let colors = |tree: &mut WidgetTree| {
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::FillPath {
                    brush: Brush::Solid(color),
                    ..
                } => Some(*color),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(colors(&mut tree).is_empty());
    let base = Instant::now();
    let send = |tree: &mut WidgetTree, pointer, phase, y, millis| {
        tree.dispatch_gesture(PointerEvent {
            pointer,
            phase,
            position: Offset::new(200., y),
            time: base + Duration::from_millis(millis),
        });
    };
    let frame = |tree: &mut WidgetTree, millis| {
        tree.update_compositor(base + Duration::from_millis(millis))
            .unwrap();
        tree.layout(limits).unwrap();
    };
    for (phase, y) in [
        (PointerPhase::Down, 200.),
        (PointerPhase::Move, 300.),
        (PointerPhase::Up, 300.),
    ] {
        send(&mut tree, 1, phase, y, 0);
    }
    assert!(colors(&mut tree).is_empty());
    for millis in [0, 100] {
        frame(&mut tree, millis);
        assert!(colors(&mut tree).is_empty());
    }
    send(&mut tree, 2, PointerPhase::Down, 200., 100);
    frame(&mut tree, 200);
    assert!(colors(&mut tree).is_empty());
    send(&mut tree, 2, PointerPhase::Up, 200., 200);
    assert!(colors(&mut tree).is_empty());

    inputs.borrow_mut().clear();
    send(&mut tree, 3, PointerPhase::Down, 200., 200);
    let mut alphas = Vec::new();
    for step in 0..10 {
        let event_time = 200 + step * 20;
        let y = 200. + (step + 1) as f32 * 5.;
        send(&mut tree, 3, PointerPhase::Move, y, event_time);
        frame(&mut tree, event_time + 20);
        alphas.push(colors(&mut tree).first().map_or(0, |color| color.alpha));
    }
    assert_eq!(alphas, [0, 0, 1, 3, 4, 6, 8, 10, 11, 13]);
    assert_eq!(&*inputs.borrow(), &[(-5., 600.); 10]);
    send(&mut tree, 3, PointerPhase::Up, 250., 400);
    assert_eq!(colors(&mut tree), [Color::rgba(255, 255, 255, 13)]);
    for millis in [400, 1_400] {
        frame(&mut tree, millis);
    }
    assert!(colors(&mut tree).is_empty());
}

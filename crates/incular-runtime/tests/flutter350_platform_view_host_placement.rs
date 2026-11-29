use std::collections::BTreeMap;

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent, PlatformViewId};
use incular_runtime::Runtime;
use incular_widgets::{PlatformViewController, PlatformViewSurface, Positioned, Stack, Widget};

#[derive(Debug, PartialEq)]
struct View {
    factory: String,
    direction: TextDirection,
    bounds: Option<Rect>,
}

#[derive(Default)]
struct Host(BTreeMap<PlatformViewId, View>);

impl Host {
    fn process(&mut self, runtime: &mut Runtime) -> Vec<PlatformViewCommand> {
        let commands = runtime.take_platform_view_commands();
        for command in &commands {
            match command {
                PlatformViewCommand::Create {
                    id,
                    view_type,
                    layout_direction,
                    initial_layout,
                    ..
                } => {
                    assert!(
                        self.0
                            .insert(
                                *id,
                                View {
                                    factory: view_type.clone(),
                                    direction: *layout_direction,
                                    bounds: *initial_layout,
                                }
                            )
                            .is_none(),
                        "the fixture registers each native view once"
                    );
                    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
                        PlatformViewHostEvent::Created(*id),
                    ));
                }
                PlatformViewCommand::Place {
                    id,
                    bounds,
                    visible_bounds,
                    visible,
                } => {
                    assert!(*visible);
                    assert_eq!(bounds, visible_bounds);
                    self.0
                        .get_mut(id)
                        .expect("placement requires an installed view")
                        .bounds = Some(*bounds);
                }
                PlatformViewCommand::Dispose { id } => {
                    assert!(self.0.remove(id).is_some());
                }
                other => panic!("unexpected host operation: {other:?}"),
            }
        }
        commands
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn layer(controller: &PlatformViewController, bounds: Rect) -> Widget {
    Positioned::new(PlatformViewSurface::new(controller.clone()))
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .width(bounds.size.width)
        .height(bounds.size.height)
        .into()
}

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children).clip_behavior(Clip::None).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 700.)))
        .unwrap();
}

#[test]
fn host_resizes_only_the_addressed_view_and_can_update_its_offset_after_creation() {
    let a = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let b = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    let first = rect(0., 0., 100., 100.);
    let build = |bounds| scene([layer(&a, first), layer(&b, bounds)]);
    let mut runtime = Runtime::new(build(rect(0., 0., 200., 300.))).unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    let initial = host.process(&mut runtime);
    assert!(a.is_created() && b.is_created());
    assert_eq!(host.0[&a.id()].bounds, Some(first));
    assert_eq!(host.0[&a.id()].direction, TextDirection::Ltr);
    assert_eq!(host.0[&b.id()].bounds, Some(rect(0., 0., 200., 300.)));
    assert_eq!(host.0[&b.id()].direction, TextDirection::Rtl);
    assert_eq!(host.0[&b.id()].factory, "webview");
    let creations: Vec<_> = initial
        .iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Create {
                id,
                view_type,
                layout_direction,
                initial_layout,
                ..
            } => Some((*id, view_type.as_str(), *layout_direction, *initial_layout)),
            _ => None,
        })
        .collect();
    assert_eq!(
        creations,
        [
            (a.id(), "webview", TextDirection::Ltr, Some(first)),
            (
                b.id(),
                "webview",
                TextDirection::Rtl,
                Some(rect(0., 0., 200., 300.))
            ),
        ]
    );

    let root = runtime.tree().root().unwrap();
    for bounds in [rect(0., 0., 500., 500.), rect(10., 20., 500., 500.)] {
        runtime.schedule_update(root, build(bounds)).unwrap();
        frame(&mut runtime);
        assert_eq!(
            host.process(&mut runtime),
            [PlatformViewCommand::Place {
                id: b.id(),
                bounds,
                visible_bounds: bounds,
                visible: true,
            }]
        );
        assert_eq!(host.0[&a.id()].bounds, Some(first));
        assert_eq!(host.0[&b.id()].bounds, Some(bounds));
    }

    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
}

#[test]
fn two_layoutless_views_are_installed_and_disposal_leaves_the_other_live() {
    let a = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let b = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    assert!(a.create_without_layout());
    assert!(b.create_without_layout());
    let mut runtime = Runtime::new(scene([
        layer(&a, rect(0., 0., 0., 0.)),
        layer(&b, rect(10., 20., 0., 0.)),
    ]))
    .unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    let commands = host.process(&mut runtime);
    assert_eq!(commands.len(), 2);
    assert!(commands.iter().all(|command| matches!(
        command,
        PlatformViewCommand::Create {
            initial_layout: None,
            ..
        }
    )));
    assert_eq!(host.0.len(), 2);
    assert!(a.is_created() && b.is_created());
    for id in [a.id(), b.id()] {
        assert_eq!(host.0[&id].factory, "webview");
        assert_eq!(host.0[&id].bounds, None);
    }

    b.dispose();
    assert_eq!(
        host.process(&mut runtime),
        [PlatformViewCommand::Dispose { id: b.id() }]
    );
    assert!(a.is_created() && b.is_disposed());
    assert_eq!(host.0.keys().copied().collect::<Vec<_>>(), [a.id()]);
    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
}

#[test]
fn a_layout_required_view_does_not_publish_a_position_before_creation() {
    let view = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let mut runtime = Runtime::new(scene([layer(&view, rect(0., 0., 0., 0.))])).unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene([layer(&view, rect(10., 20., 0., 0.))]))
        .unwrap();
    frame(&mut runtime);
    assert!(view.awaiting_creation());
    assert!(host.process(&mut runtime).is_empty());

    let bounds = rect(10., 20., 100., 100.);
    runtime
        .schedule_update(root, scene([layer(&view, bounds)]))
        .unwrap();
    frame(&mut runtime);
    let commands = host.process(&mut runtime);
    assert!(
        matches!(commands.first(), Some(PlatformViewCommand::Create {
        initial_layout: Some(initial), ..
    }) if *initial == bounds)
    );
    assert!(view.is_created());
    assert_eq!(host.0[&view.id()].bounds, Some(bounds));
}

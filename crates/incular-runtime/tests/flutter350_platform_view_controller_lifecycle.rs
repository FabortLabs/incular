use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent, PlatformViewId};
use incular_runtime::Runtime;
use incular_widgets::{
    Padding, PlatformViewController, PlatformViewSurface, SizedBox, UiKitView, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(200., 120.)))
        .unwrap();
}

fn acknowledge(runtime: &mut Runtime, id: PlatformViewId) {
    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
        PlatformViewHostEvent::Created(id),
    ));
}

fn created(commands: &[PlatformViewCommand]) -> PlatformViewId {
    let [id] = commands
        .iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Create { id, .. } => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>()
        .try_into()
        .expect("one new controller");
    id
}

#[test]
fn a_pending_view_replacement_retires_the_old_callback_and_late_host_ack() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let view = |kind: &'static str| -> Widget {
        let reports = reports.clone();
        Padding::all(
            8.,
            UiKitView::new(kind)
                .layout_direction(TextDirection::Rtl)
                .on_platform_view_created(move |id| reports.borrow_mut().push((kind, id))),
        )
        .into()
    };
    let mut runtime = Runtime::new(view("web")).unwrap();
    frame(&mut runtime);
    let commands = runtime.take_platform_view_commands();
    let old = created(&commands);
    assert!(
        !commands
            .iter()
            .any(|cmd| matches!(cmd, PlatformViewCommand::Place { visible: true, .. }))
    );
    assert!(reports.borrow().is_empty());

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view("map")).unwrap();
    frame(&mut runtime);
    let commands = runtime.take_platform_view_commands();
    let replacement = created(&commands);
    assert_ne!(old, replacement);
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, PlatformViewCommand::Dispose { id } if *id == old))
    );
    assert!(
        !commands
            .iter()
            .any(|cmd| matches!(cmd, PlatformViewCommand::Place { visible: true, .. }))
    );
    assert!(!runtime.frame_requested());

    acknowledge(&mut runtime, old);
    assert!(
        !runtime.frame_requested(),
        "retired view must not wake the frame"
    );
    assert!(runtime.take_platform_view_commands().is_empty());
    assert!(reports.borrow().is_empty());

    acknowledge(&mut runtime, replacement);
    assert!(runtime.frame_requested());
    assert_eq!(&*reports.borrow(), &[("map", replacement)]);
    assert!(
        runtime.take_platform_view_commands().is_empty(),
        "placement waits for a frame"
    );
    frame(&mut runtime);
    let commands = runtime.take_platform_view_commands();
    assert!(commands.iter().any(|cmd| matches!(cmd, PlatformViewCommand::Place { id, visible: true, .. } if *id == replacement)));
    assert!(!commands.iter().any(|cmd| cmd.id() == old));

    acknowledge(&mut runtime, replacement);
    assert!(!runtime.frame_requested());
    assert_eq!(&*reports.borrow(), &[("map", replacement)]);
}

#[test]
fn assigning_the_same_immutable_controller_does_not_dirty_or_repaint_its_surface() {
    let controller = PlatformViewController::new("web", vec![], TextDirection::Ltr);
    let view = || Widget::from(PlatformViewSurface::new(controller.clone()));
    let mut runtime = Runtime::new(view()).unwrap();
    frame(&mut runtime);
    let id = created(&runtime.take_platform_view_commands());
    acknowledge(&mut runtime, id);
    frame(&mut runtime);
    let _ = runtime.take_platform_view_commands();

    let root = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(root).unwrap();
    let paint_count = runtime.tree().diagnostics().paints;
    assert_eq!(runtime.tree().render_needs_paint(render), Some(false));
    runtime.schedule_update(root, view()).unwrap();
    assert_eq!(runtime.tree().render_needs_paint(render), Some(false));
    frame(&mut runtime);
    assert_eq!(runtime.tree().render_id(root), Some(render));
    assert_eq!(runtime.tree().render_needs_paint(render), Some(false));
    assert_eq!(runtime.tree().diagnostics().paints, paint_count);
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn detached_render_surface_accepts_host_creation_without_waking_or_repainting() {
    let controller = PlatformViewController::new("web", vec![], TextDirection::Ltr);
    let view = || {
        Widget::from(Padding::all(
            8.,
            PlatformViewSurface::new(controller.clone()),
        ))
    };
    let mut runtime = Runtime::new(view()).unwrap();
    frame(&mut runtime);
    let id = created(&runtime.take_platform_view_commands());
    assert!(!controller.is_created());

    let root = runtime.tree().root().unwrap();
    let old_child = runtime.tree().children(root).unwrap()[0];
    let old_render = runtime.tree().render_id(old_child).unwrap();
    runtime
        .schedule_update(root, Padding::all(8., SizedBox::new()).into())
        .unwrap();
    frame(&mut runtime);
    let _ = runtime.take_platform_view_commands();
    assert!(!runtime.frame_requested());
    assert!(runtime.tree().render_object_kind(old_render).is_none());
    assert!(!controller.is_disposed(), "the caller owns this controller");
    let paints = runtime.tree().diagnostics().paints;

    acknowledge(&mut runtime, id);
    assert!(controller.is_created());
    assert!(
        !runtime.frame_requested(),
        "there is no render surface to dirty"
    );
    assert_eq!(runtime.tree().diagnostics().paints, paints);
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime.schedule_update(root, view()).unwrap();
    frame(&mut runtime);
    let commands = runtime.take_platform_view_commands();
    assert!(commands.iter().any(|command| matches!(command,
        PlatformViewCommand::Place { id: placed, visible: true, .. } if *placed == id
    )));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlatformViewCommand::Create { .. }))
    );
}

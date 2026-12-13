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

#[test]
fn linked_view_factory_cannot_issue_two_controllers_for_its_reserved_id() {
    use incular_config::Alignment;
    use incular_widgets::{Align, PlatformViewIdClaimError, PlatformViewLink};
    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    for (view_type, direction) in [
        ("android.webview", TextDirection::Ltr),
        ("uikit.webview", TextDirection::Rtl),
    ] {
        let saved = Rc::new(RefCell::new(None));
        let retain = saved.clone();
        let surfaces = Rc::new(Cell::new(0));
        let observe_surface = surfaces.clone();
        let link = PlatformViewLink::new(
            view_type,
            move |params| {
                let mut wrong = params.clone();
                wrong.id = PlatformViewId(params.id.0.wrapping_add(1));
                assert_eq!(
                    wrong.try_create_controller(vec![0], direction).unwrap_err(),
                    PlatformViewIdClaimError::WrongId {
                        expected: params.id,
                        actual: wrong.id
                    }
                );
                wrong.on_platform_view_created(wrong.id);
                let controller = params.create_controller(vec![1, 2], direction);
                let second = catch_unwind(AssertUnwindSafe(|| {
                    params.clone().create_controller(vec![3, 4], direction)
                }));
                assert!(
                    second.is_err(),
                    "one reservation must not create two controllers"
                );
                assert_eq!(
                    params
                        .try_create_controller(vec![5], direction)
                        .unwrap_err(),
                    PlatformViewIdClaimError::AlreadyClaimed(params.id)
                );
                *retain.borrow_mut() = Some(params);
                controller
            },
            move |_, controller| {
                observe_surface.set(observe_surface.get() + 1);
                PlatformViewSurface::new(controller).into()
            },
        );

        let mut runtime = Runtime::new(Align::new(Alignment::CENTER, link).into()).unwrap();
        frame(&mut runtime);
        let issued = runtime.take_platform_view_commands();
        let id = created(&issued);
        assert_eq!(
            surfaces.get(),
            0,
            "an altered reservation must not acknowledge the genuine view"
        );
        assert!(issued.iter().any(|command| matches!(
            command,
            PlatformViewCommand::Create {
                view_type: name,
                creation_params,
                layout_direction,
                initial_layout: Some(bounds),
                ..
            } if name == view_type && creation_params == &[1, 2]
                && *layout_direction == direction && bounds.size == Size::new(200., 120.)
        )));

        acknowledge(&mut runtime, id);
        frame(&mut runtime);
        let following = runtime.take_platform_view_commands();
        assert_eq!(surfaces.get(), 1);
        assert!(issued.iter().chain(&following).any(|command| matches!(
            command, PlatformViewCommand::Place { id: actual, visible: true, .. } if *actual == id
        )));
        assert!(!following.iter().any(|command| matches!(
            command,
            PlatformViewCommand::Create { .. } | PlatformViewCommand::Dispose { .. }
        )));

        let root = runtime.tree().root().unwrap();
        runtime
            .schedule_update(
                root,
                Align::new(Alignment::CENTER, SizedBox::shrink()).into(),
            )
            .unwrap();
        frame(&mut runtime);
        assert_eq!(
            runtime.take_platform_view_commands(),
            [PlatformViewCommand::Dispose { id }]
        );
        let params = saved.borrow_mut().take().unwrap();
        assert_eq!(
            params.try_create_controller(vec![], direction).unwrap_err(),
            PlatformViewIdClaimError::Retired(id)
        );
        assert!(runtime.take_platform_view_commands().is_empty());
    }
}

#[test]
fn an_aborted_link_factory_retires_its_unclaimed_reservation() {
    use incular_core::FlutterError;
    use incular_widgets::{PlatformViewIdClaimError, PlatformViewLink};

    let saved = Rc::new(RefCell::new(None));
    let retain = saved.clone();
    let link = PlatformViewLink::new(
        "failed.webview",
        move |params| {
            *retain.borrow_mut() = Some(params);
            panic!("factory failed before creating the native view");
        },
        |_, controller| PlatformViewSurface::new(controller).into(),
    );
    let reports = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |report| reports.borrow_mut().push(report.to_string())
        },
        || {
            let mut runtime = Runtime::new(link.into()).unwrap();
            frame(&mut runtime);
            runtime
        },
    );
    assert_eq!(reports.borrow().len(), 1);
    assert!(reports.borrow()[0].contains("factory failed before creating the native view"));
    assert!(runtime.take_platform_view_commands().is_empty());

    let params = saved.borrow_mut().take().unwrap();
    assert_eq!(
        params
            .try_create_controller(vec![], TextDirection::Ltr)
            .unwrap_err(),
        PlatformViewIdClaimError::Retired(params.id)
    );
    params.on_platform_view_created(params.id);
    params.on_focus_changed(true);
    assert!(runtime.take_platform_view_commands().is_empty());
    runtime.tree().verify_invariants().unwrap();
}

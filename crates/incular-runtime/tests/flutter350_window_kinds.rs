//! Flutter's dialog, tooltip, popup and satellite window controllers
//! (`widgets/windowing_test.dart`) as Incular window kinds. Each side
//! window's scope reports its own kind, and a tooltip never activates.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowEvent, WindowId, WindowKind, WindowLifecycle, WindowOptions};
use incular_runtime::{Application, NativeWindowCommand};
use incular_widgets::{
    Builder, Column, SizedBox, View, ViewAnchor, ViewAnchorController, ViewController, ViewId,
    ViewMetrics, Widget, WindowScope,
};

const KINDS: [WindowKind; 4] = [
    WindowKind::Dialog,
    WindowKind::Tooltip,
    WindowKind::Popup,
    WindowKind::Satellite,
];

type Reads = Rc<RefCell<Vec<(usize, WindowKind, Option<WindowKind>, bool, Option<bool>)>>>;

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(80., 64.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
}

/// Mounts one side window of each kind and returns their window ids in
/// [`KINDS`] order.
fn mount(reads: &Reads, primary: &Reads) -> (Application, WindowId, [WindowId; 4]) {
    let controls = Rc::new(RefCell::new(Vec::<ViewAnchorController>::new()));
    let mut app = Application::new_with_options(WindowOptions::new("Parent"), {
        let reads = reads.clone();
        let primary = primary.clone();
        move |context| {
            let mut hosts = controls.borrow_mut();
            if hosts.is_empty() {
                for kind in KINDS {
                    let options = WindowOptions::new(format!("{kind:?}")).with_kind(kind);
                    hosts.push(ViewAnchorController::with_host(
                        context.auxiliary_view_host(options).unwrap(),
                    ));
                }
            }
            let primary = primary.clone();
            let own = Builder::new(move |context| {
                primary.borrow_mut().push((
                    usize::MAX,
                    WindowScope::kind_of(context),
                    WindowScope::maybe_kind_of(context),
                    WindowScope::is_activated_of(context),
                    WindowScope::maybe_is_activated_of(context),
                ));
                SizedBox::shrink().into()
            });
            let anchors = (0..KINDS.len()).map(|slot| {
                let reads = reads.clone();
                let widget = Builder::new(move |context| {
                    reads.borrow_mut().push((
                        slot,
                        WindowScope::kind_of(context),
                        WindowScope::maybe_kind_of(context),
                        WindowScope::is_activated_of(context),
                        WindowScope::maybe_is_activated_of(context),
                    ));
                    SizedBox::shrink().into()
                });
                let view = ViewController::new(
                    ViewId::new(2000 + slot as u64),
                    ViewMetrics::new(80, 64, 1.),
                    RuntimeEnvironment::default(),
                );
                Widget::from(
                    ViewAnchor::with_view(
                        View::with_controller(view, widget),
                        Widget::box_(Size::new(24., 24.), Color::WHITE),
                    )
                    .with_controller(hosts[slot].clone()),
                )
            });
            Column::new(std::iter::once(own.into()).chain(anchors)).into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let _ = app.take_native_window_commands();
    frame(&mut app, parent);
    let created: Vec<_> = app
        .take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Create { window_id, options } => Some((window_id, options.kind)),
            _ => None,
        })
        .collect();
    let ids = KINDS.map(|kind| {
        let &(id, _) = created
            .iter()
            .find(|(_, created)| *created == kind)
            .expect("the host creates a native window of each requested kind");
        id
    });
    for id in ids {
        frame(&mut app, id);
    }
    (app, parent, ids)
}

#[test]
fn each_side_window_scope_reports_its_own_kind() {
    // windowing_test.dart :496, :516, :536, :556 (`WindowScope.of`) and
    // :598, :618, :640, :660 (`WindowScope.maybeOf`).
    let (reads, primary) = (Reads::default(), Reads::default());
    let (_app, _parent, _ids) = mount(&reads, &primary);
    let reads = reads.take();
    assert_eq!(reads.len(), KINDS.len());
    for (slot, kind, maybe_kind, ..) in reads {
        assert_eq!(kind, KINDS[slot]);
        assert_eq!(maybe_kind, Some(KINDS[slot]));
    }
    let primary = primary.take();
    assert_eq!(primary[0].1, WindowKind::Regular);
    assert_eq!(primary[0].2, Some(WindowKind::Regular));
}

#[test]
fn activated_side_windows_report_activation_except_the_tooltip() {
    // windowing_test.dart :1140–:1206 (`WindowScope.isActivatedOf`) and
    // :1250–:1316 (`maybeIsActivatedOf`): dialog, popup and satellite
    // windows are active, a tooltip never is.
    let (reads, primary) = (Reads::default(), Reads::default());
    let (mut app, parent, ids) = mount(&reads, &primary);
    // Nothing is active until its host confirms focus.
    assert!(
        reads
            .take()
            .iter()
            .all(|read| !read.3 && read.4 == Some(false))
    );

    for (slot, id) in ids.into_iter().enumerate() {
        app.handle_window_event(WindowEvent::lifecycle(id, WindowLifecycle::Focused));
        frame(&mut app, id);
        let expected = KINDS[slot] != WindowKind::Tooltip;
        let changed = reads.take();
        if expected {
            assert_eq!(changed.len(), 1, "{:?}", KINDS[slot]);
            assert_eq!(changed[0].0, slot);
            assert!(changed[0].3);
            assert_eq!(changed[0].4, Some(true));
        } else {
            // A host that reports focus anyway does not activate a tooltip,
            // so its readers do not even rebuild.
            assert!(changed.is_empty(), "a tooltip reported activation");
        }
    }
    // The regular primary window activates as usual.
    app.handle_window_event(WindowEvent::lifecycle(parent, WindowLifecycle::Focused));
    frame(&mut app, parent);
    assert!(primary.take().last().is_some_and(|read| read.3));
}

#[test]
fn only_tooltip_windows_cannot_activate() {
    let mut options = WindowOptions::new("Tip").with_kind(WindowKind::Tooltip);
    assert!(!options.kind.can_activate());
    options.kind = WindowKind::Popup;
    assert!(options.kind.can_activate());
    assert!(WindowKind::Dialog.can_activate() && WindowKind::Satellite.can_activate());
    assert_eq!(WindowOptions::default().kind, WindowKind::Regular);
}

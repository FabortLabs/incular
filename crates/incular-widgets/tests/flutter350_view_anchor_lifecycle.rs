//! Retained auxiliary-view ownership, independently of the OS window backend.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Rect, Size};
use incular_widgets::{
    AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewRequest, Column,
    SizedBox, View, ViewAnchor, ViewAnchorController, ViewController, ViewId, ViewMetrics, Widget,
    internal::WidgetTree,
};

#[derive(Default)]
struct Host {
    created: Cell<u64>,
    disposed: RefCell<Vec<AuxiliaryViewHandle>>,
    updated: RefCell<Vec<ViewMetrics>>,
    unsupported: bool,
}

impl AuxiliaryViewHost for Host {
    fn create(
        &self,
        request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        self.created.set(self.created.get() + 1);
        if self.unsupported {
            return Err(AuxiliaryViewError::Unsupported);
        }
        Ok(AuxiliaryViewHandle {
            view_id: request.view_id,
            token: self.created.get(),
        })
    }

    fn update(
        &self,
        _: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
    ) -> Result<(), AuxiliaryViewError> {
        self.updated.borrow_mut().push(request.metrics);
        Ok(())
    }

    fn dispose(&self, handle: AuxiliaryViewHandle) {
        self.disposed.borrow_mut().push(handle);
    }
}

fn descriptor(controller: ViewAnchorController) -> Widget {
    ViewAnchor::with_view(
        View::new(ViewId::new(600), SizedBox::shrink()),
        SizedBox::shrink(),
    )
    .with_controller(controller)
    .into()
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let _ = tree.paint();
}

#[test]
fn removing_the_anchor_releases_its_side_view_even_if_the_controller_survives() {
    let host = Rc::new(Host::default());
    let controller = ViewAnchorController::with_host(host.clone());
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Column::new(vec![descriptor(controller.clone())]).into())
        .unwrap();
    layout(&mut tree);
    let first = controller.active_handle().unwrap();
    assert!(controller.data().attached);

    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .unwrap();
    layout(&mut tree);
    assert!(!controller.data().attached);
    assert_eq!(controller.active_handle(), None);
    assert_eq!(host.disposed.borrow().as_slice(), [first]);

    tree.update(
        root,
        Column::new(vec![descriptor(controller.clone())]).into(),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(host.created.get(), 2);
    assert_ne!(controller.active_handle(), Some(first));
    assert_eq!(host.disposed.borrow().as_slice(), [first]);
}

#[test]
fn repeating_a_host_rejection_does_not_emit_a_change_or_requeue_work() {
    let host = Rc::new(Host {
        unsupported: true,
        ..Host::default()
    });
    let controller = ViewAnchorController::with_host(host.clone());
    let notifications = Rc::new(Cell::new(0));
    let _subscription = controller.subscribe({
        let notifications = notifications.clone();
        move |_| notifications.set(notifications.get() + 1)
    });
    let request = AuxiliaryViewRequest {
        view_id: ViewId::new(77),
        child: SizedBox::shrink().into(),
        metrics: ViewMetrics::new(40, 20, 1.),
        environment: RuntimeEnvironment::default(),
        anchor: Rect::default(),
        positioner: None,
        title: None,
    };
    for _ in 0..3 {
        assert_eq!(
            controller.sync(request.clone()),
            Err(AuxiliaryViewError::Unsupported)
        );
    }
    assert_eq!(
        host.created.get(),
        3,
        "independent requests may still retry the host"
    );
    assert_eq!(
        notifications.get(),
        1,
        "the unchanged failure does not dirty the anchor again"
    );
    assert!(!controller.data().attached);
}

#[test]
fn view_metrics_update_the_active_side_view_and_disposal_releases_it() {
    let host = Rc::new(Host::default());
    let anchor = ViewAnchorController::with_host(host.clone());
    let view = ViewController::new(
        ViewId::new(19),
        ViewMetrics::new(40, 20, 1.),
        RuntimeEnvironment::default(),
    );
    let mut tree = WidgetTree::new();
    tree.mount(
        ViewAnchor::with_view(
            View::with_controller(view.clone(), SizedBox::shrink()),
            SizedBox::shrink(),
        )
        .with_controller(anchor.clone())
        .into(),
    )
    .unwrap();
    layout(&mut tree);
    let handle = anchor.active_handle().unwrap();
    let changed = ViewMetrics::new(120, 60, 2.);
    assert!(view.update_metrics(changed));
    layout(&mut tree);
    assert_eq!(anchor.active_handle(), Some(handle));
    assert_eq!(host.updated.borrow().as_slice(), [changed]);
    assert_eq!(host.created.get(), 1);

    view.dispose();
    layout(&mut tree);
    assert_eq!(anchor.active_handle(), None);
    assert_eq!(host.disposed.borrow().as_slice(), [handle]);
}

#[test]
fn replacing_the_view_id_closes_the_old_host_handle_before_creating_another() {
    let host = Rc::new(Host::default());
    let anchor = ViewAnchorController::with_host(host.clone());
    let mut tree = WidgetTree::new();
    let view_for = |id| -> Widget {
        ViewAnchor::with_view(
            View::new(ViewId::new(id), SizedBox::shrink()),
            SizedBox::shrink(),
        )
        .with_controller(anchor.clone())
        .into()
    };
    let root = tree.mount(Column::new(vec![view_for(19)]).into()).unwrap();
    layout(&mut tree);
    let old = anchor.active_handle().unwrap();
    tree.update(root, Column::new(vec![view_for(20)]).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(host.disposed.borrow().as_slice(), [old]);
    assert_eq!(host.created.get(), 2);
    assert!(host.updated.borrow().is_empty());
    assert_eq!(anchor.active_handle().unwrap().view_id, ViewId::new(20));
}

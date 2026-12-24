//! The bookkeeping between the runtime's platform view commands and a
//! toolkit's own view objects.

use incular_config::TextDirection;
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_host::{
    NativeViewFactories, NativeViewHost, NativeViewRequest, NativeViewSlot, NativeViews,
};
use incular_platform::{
    PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand as Command,
    PlatformViewHostEvent, PlatformViewId, PlatformViewPointerEvent,
};
use std::cell::RefCell;

struct Toolkit {
    factories: NativeViewFactories<String>,
    calls: RefCell<Vec<String>>,
}

impl Toolkit {
    fn log(&self, view: &str, call: impl std::fmt::Display) {
        self.calls.borrow_mut().push(format!("{view} {call}"));
    }
}

impl NativeViews for Toolkit {
    type View = String;

    fn create(&self, request: NativeViewRequest<'_>) -> Result<String, PlatformOperationError> {
        self.factories.create(request)
    }

    fn place(&self, view: &String, slot: Option<NativeViewSlot>) {
        match slot {
            Some(slot) => self.log(view, format_args!("at {:?}", numbers(slot))),
            None => self.log(view, "hidden"),
        }
    }

    fn set_direction(&self, view: &String, direction: TextDirection) {
        self.log(view, format_args!("{direction:?}"));
    }

    fn accept_gesture(&self, view: &String) {
        self.log(view, "accept");
    }

    fn reject_gesture(&self, view: &String) {
        self.log(view, "reject");
    }

    fn clear_focus(&self, view: &String) {
        self.log(view, "blur");
    }

    fn remove(&self, view: String) {
        self.log(&view, "removed");
    }
}

fn numbers(slot: NativeViewSlot) -> [[f32; 4]; 2] {
    [slot.clip, slot.view].map(|rect| {
        [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ]
    })
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn host() -> NativeViewHost<Toolkit> {
    let factories = NativeViewFactories::default();
    factories.register("map", |request| {
        format!("map{}{:?}", request.id.0, request.params)
    });
    NativeViewHost::new(Toolkit {
        factories,
        calls: RefCell::default(),
    })
}

fn create(id: u64, view_type: &str) -> Command {
    Command::Create {
        id: PlatformViewId(id),
        view_type: view_type.into(),
        creation_params: vec![7],
        layout_direction: TextDirection::Ltr,
        initial_layout: None,
    }
}

fn place(id: u64, bounds: Rect, visible_bounds: Rect, visible: bool) -> Command {
    Command::Place {
        id: PlatformViewId(id),
        bounds,
        visible_bounds,
        visible,
    }
}

fn pointer(id: u64, phase: PointerPhase) -> Command {
    Command::Pointer {
        id: PlatformViewId(id),
        event: PlatformViewPointerEvent {
            pointer: 1,
            kind: PointerDeviceKind::Touch,
            phase,
            local_position: Offset::ZERO,
            buttons: 1,
            embedder_id: 0,
        },
    }
}

#[test]
fn a_view_is_created_placed_and_removed_once() {
    let host = host();
    let id = PlatformViewId(3);
    assert_eq!(
        host.apply(&create(3, "map")),
        Some(PlatformViewHostEvent::Created(id))
    );
    assert_eq!(
        host.apply(&create(3, "map")),
        Some(PlatformViewHostEvent::Created(id)),
        "a repeated request is answered with the view there is"
    );
    let bounds = rect(10., 20., 100., 50.);
    for command in [
        place(3, bounds, bounds, true),
        // Scrolled half out at the top, below a header that ends at 40.
        place(3, bounds, rect(0., 40., 500., 500.), true),
        place(3, bounds, rect(0., 70., 500., 500.), true),
        place(3, bounds, bounds, false),
        Command::SetDirection {
            id,
            direction: TextDirection::Rtl,
        },
        pointer(3, PointerPhase::Down),
        pointer(3, PointerPhase::Move),
        Command::RejectCurrentDarwinGesture { id },
        Command::ClearFocus { id },
        Command::Dispose { id },
        Command::Dispose { id },
        Command::ClearFocus { id },
    ] {
        assert_eq!(host.apply(&command), None);
    }
    assert_eq!(
        *host.toolkit().calls.borrow(),
        [
            "map3[7] at [[10.0, 20.0, 100.0, 50.0], [0.0, 0.0, 100.0, 50.0]]",
            "map3[7] at [[10.0, 40.0, 100.0, 30.0], [0.0, -20.0, 100.0, 50.0]]",
            "map3[7] hidden",
            "map3[7] hidden",
            "map3[7] Rtl",
            "map3[7] accept",
            "map3[7] reject",
            "map3[7] blur",
            "map3[7] removed",
        ]
    );
}

#[test]
fn an_unknown_view_type_is_reported_by_name() {
    let host = host();
    let Some(PlatformViewHostEvent::CreationFailed(report)) = host.apply(&create(1, "video"))
    else {
        panic!("a view without a factory was created");
    };
    assert_eq!(report.id, PlatformViewId(1));
    assert_eq!(report.error.kind(), PlatformOperationErrorKind::Unsupported);
    assert!(report.error.to_string().contains("\"video\""));
    assert_eq!(host.view(report.id), None);
    host.apply(&place(1, rect(0., 0., 9., 9.), rect(0., 0., 9., 9.), true));
    assert!(host.toolkit().calls.borrow().is_empty());
}

#[test]
fn a_closing_window_takes_its_views_along() {
    let host = host();
    host.apply(&create(1, "map"));
    host.apply(&create(2, "map"));
    host.clear();
    assert_eq!(host.view(PlatformViewId(1)), None);
    assert_eq!(host.toolkit().calls.borrow().len(), 2);
}

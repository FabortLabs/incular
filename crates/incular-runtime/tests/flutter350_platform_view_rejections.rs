use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PointerPhase, Size, time::Instant};
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent};
use incular_runtime::Runtime;
use incular_widgets::internal::{PointerData, PointerDataChange};
use incular_widgets::{
    GestureDetector, GestureRecognizerFactoryWithHandlers, PlatformViewController,
    PlatformViewSurface, VerticalDragGestureRecognizer,
};

struct Fixture {
    runtime: Runtime,
    view: PlatformViewController,
    parent_starts: Rc<Cell<usize>>,
    now: Instant,
}

impl Fixture {
    fn new() -> Self {
        let view = PlatformViewController::new("native", Vec::new(), TextDirection::Ltr);
        let factory =
            GestureRecognizerFactoryWithHandlers::<VerticalDragGestureRecognizer>::with_initializer(
                |_| {},
            );
        let parent_starts = Rc::new(Cell::new(0));
        let root = GestureDetector::new(
            PlatformViewSurface::new(view.clone()).gesture_recognizers([factory]),
        )
        .on_horizontal_drag_start({
            let parent_starts = parent_starts.clone();
            move |_| parent_starts.set(parent_starts.get() + 1)
        });
        let mut runtime = Runtime::new(root.into()).unwrap();
        let now = Instant::now();
        let constraints = Constraints::tight(Size::new(200., 200.));
        runtime.run_frame_at(constraints, now).unwrap();
        let setup = runtime.take_platform_view_commands();
        assert!(matches!(
            setup.first(),
            Some(PlatformViewCommand::Create { id, .. }) if *id == view.id()
        ));
        let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
            PlatformViewHostEvent::Created(view.id()),
        ));
        runtime.run_frame_at(constraints, now).unwrap();
        let _ = runtime.take_platform_view_commands();
        Self {
            runtime,
            view,
            parent_starts,
            now,
        }
    }

    fn sample(
        &mut self,
        pointer: u64,
        embedder_id: u64,
        change: PointerDataChange,
        position: (f32, f32),
        delta: (f32, f32),
    ) {
        self.now += Duration::from_millis(16);
        self.runtime.handle_pointer_data_packet(
            1,
            1.,
            [PointerData {
                view_id: 1,
                device: 4,
                pointer,
                embedder_id,
                physical_position: Offset::new(position.0, position.1),
                physical_delta: Offset::new(delta.0, delta.1),
                ..PointerData::new(change, self.now)
            }],
        );
    }

    fn take(&mut self) -> Vec<PlatformViewCommand> {
        self.runtime.take_platform_view_commands()
    }
}

#[test]
fn platform_arena_loss_rejects_the_native_down_identity_not_the_last_sample() {
    use PointerDataChange::{Down, Move, Up};

    let mut fixture = Fixture::new();
    fixture.sample(1, 12345, Down, (10., 10.), (0., 0.));
    assert!(fixture.take().is_empty());
    fixture.sample(1, 55555, Move, (90., 10.), (80., 0.));
    assert_eq!(fixture.parent_starts.get(), 1);
    assert_eq!(
        fixture.take(),
        [PlatformViewCommand::RejectGesture {
            id: fixture.view.id(),
            embedder_id: 12345,
        }]
    );
    fixture.sample(1, 66666, Up, (90., 10.), (0., 0.));
    assert!(fixture.take().is_empty());
}

#[test]
fn platform_arena_loss_rejects_only_the_second_finger_while_the_first_continues() {
    use PointerDataChange::{Down, Move, Up};

    let mut fixture = Fixture::new();
    fixture.sample(1, 101, Down, (10., 10.), (0., 0.));
    fixture.sample(1, 601, Move, (10., 85.), (0., 75.));
    assert_eq!(fixture.parent_starts.get(), 0);
    assert_eq!(
        fixture
            .take()
            .iter()
            .map(|command| match command {
                PlatformViewCommand::Pointer { event, .. } if event.pointer == 1 => event.phase,
                _ => panic!("expected the first finger's buffered stream: {command:?}"),
            })
            .collect::<Vec<_>>(),
        [PointerPhase::Down, PointerPhase::Move],
    );

    fixture.sample(2, 102, Down, (20., 20.), (0., 0.));
    fixture.sample(2, 602, Move, (100., 20.), (80., 0.));
    assert_eq!(fixture.parent_starts.get(), 1);
    assert_eq!(
        fixture.take(),
        [PlatformViewCommand::RejectGesture {
            id: fixture.view.id(),
            embedder_id: 102,
        }]
    );

    fixture.sample(2, 902, Up, (100., 20.), (0., 0.));
    fixture.sample(1, 901, Up, (10., 85.), (0., 0.));
    assert!(matches!(
        fixture.take().as_slice(),
        [PlatformViewCommand::Pointer { event, .. }]
            if event.pointer == 1 && event.phase == PointerPhase::Up
    ));
}

#[test]
fn platform_arena_loss_without_a_native_down_identity_sends_no_rejection() {
    use PointerDataChange::{Down, Move, Up};

    let mut fixture = Fixture::new();
    fixture.sample(1, 0, Down, (10., 10.), (0., 0.));
    fixture.sample(1, 44, Move, (90., 10.), (80., 0.));
    fixture.sample(1, 53, Up, (90., 10.), (0., 0.));
    assert_eq!(fixture.parent_starts.get(), 1);
    assert!(fixture.take().is_empty());
}

#[test]
fn a_native_cancellation_is_not_echoed_as_a_gesture_rejection() {
    use PointerDataChange::{Cancel, Down, Move};

    let mut fixture = Fixture::new();
    fixture.sample(1, 22, Down, (10., 10.), (0., 0.));
    fixture.sample(1, 33, Cancel, (10., 10.), (0., 0.));
    fixture.sample(1, 44, Move, (90., 10.), (80., 0.));
    assert_eq!(fixture.parent_starts.get(), 0);
    assert!(fixture.take().is_empty());
}

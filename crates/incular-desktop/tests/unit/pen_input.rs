use super::*;
use incular_core::{
    InputEvent, NormalizedPressure, Offset, PointerContactMetadata, StylusMetadata,
    StylusOrientation,
};
use incular_platform::PhysicalSize;
use winit::event::DeviceId;

fn metrics() -> WindowMetrics {
    WindowMetrics::new(PhysicalSize::new(500, 400), 1.25)
}

fn sample(
    token: u64,
    kind: PointerDeviceKind,
    contact: bool,
    change: NativePenChange,
) -> NativePenEvent {
    NativePenEvent {
        token,
        position: PhysicalPosition::new(40.5, 20.25),
        sample: NativePointerSample {
            device: None,
            kind,
            in_contact: Some(contact),
            sample: PointerSampleMetadata {
                pressure: Some(NormalizedPressure::new(0.37).unwrap()),
                stylus: Some(StylusMetadata {
                    orientation: StylusOrientation::from_tilt_degrees(-25., 40.),
                    barrel_button: true,
                }),
                contact: PointerContactMetadata {
                    raw_pressure: Some(0.37),
                    pressure_min: 0.,
                    pressure_max: 1.,
                    tilt: 40_f32.to_radians(),
                    ..PointerContactMetadata::DEFAULT
                },
            },
        },
        change,
    }
}

#[derive(Debug)]
struct Input {
    phase: PointerPhase,
    pointer: u64,
    device: u64,
    kind: PointerDeviceKind,
    buttons: u32,
    button: Option<u32>,
    sample: PointerSampleMetadata,
    position: Offset,
}

fn decode(events: impl IntoIterator<Item = PlatformEvent>) -> Vec<Input> {
    events
        .into_iter()
        .map(|event| {
            let PlatformEvent::Input(InputEvent::PointerWithMetadata {
                pointer,
                device,
                kind,
                buttons,
                button,
                sample,
                phase,
                position,
            }) = event
            else {
                panic!("expected native pointer");
            };
            Input {
                phase,
                pointer,
                device,
                kind,
                buttons,
                button,
                sample,
                position,
            }
        })
        .collect()
}

fn send(
    state: &mut PenInputState,
    devices: &mut PointerDeviceRegistry,
    event: NativePenEvent,
) -> Vec<Input> {
    decode(
        state
            .translate(event, metrics(), devices)
            .into_iter()
            .flatten(),
    )
}

#[test]
fn pen_hover_contact_and_release_preserve_metadata_and_fractional_dpi() {
    let mut state = PenInputState::default();
    let mut devices = PointerDeviceRegistry::default();
    let mouse = devices.id(DeviceId::dummy());
    let pen = sample(
        19,
        PointerDeviceKind::Stylus,
        false,
        NativePenChange::Sample,
    );
    let hover = send(&mut state, &mut devices, pen);
    assert_eq!(hover.len(), 1);
    assert_eq!(hover[0].phase, PointerPhase::Move);
    assert_eq!(hover[0].buttons, 0); // Barrel held in hover is metadata, not a stroke.
    assert_eq!(hover[0].sample, pen.sample.sample);
    assert_ne!(hover[0].device, mouse);
    assert_eq!(hover[0].pointer, hover[0].device);
    assert!((hover[0].position.x - 32.4).abs() < 0.001);
    assert!((hover[0].position.y - 16.2).abs() < 0.001);

    let contact = sample(19, PointerDeviceKind::Stylus, true, NativePenChange::Begin);
    let down = send(&mut state, &mut devices, contact);
    assert_eq!(down[0].phase, PointerPhase::Down);
    assert_eq!(down[0].button, Some(PRIMARY_POINTER_BUTTON));
    assert_eq!(
        down[0].buttons,
        PRIMARY_POINTER_BUTTON | SECONDARY_POINTER_BUTTON
    );
    assert_eq!(down[0].device, hover[0].device);
    let mut move_ = contact;
    move_.change = NativePenChange::Sample;
    move_.sample.sample.pressure = Some(NormalizedPressure::new(0.9).unwrap());
    let moved = send(&mut state, &mut devices, move_);
    assert_eq!(moved[0].phase, PointerPhase::Move);
    assert_eq!(moved[0].sample.pressure.unwrap().get(), 0.9);
    let up = send(&mut state, &mut devices, pen);
    assert_eq!(up[0].phase, PointerPhase::Up);
    assert_eq!(up[0].buttons, 0);
    assert_eq!(up[0].button, Some(PRIMARY_POINTER_BUTTON));
    let mut lost = pen;
    lost.change = NativePenChange::LostCapture;
    assert!(send(&mut state, &mut devices, lost).is_empty());
    lost.change = NativePenChange::Leave;
    let exit = send(&mut state, &mut devices, lost);
    assert_eq!(exit[0].phase, PointerPhase::Exit);
    assert!(state.contacts.is_empty());
}

#[test]
fn pen_eraser_transition_cancels_old_stroke_without_aliasing_other_devices() {
    let mut state = PenInputState::default();
    let mut devices = PointerDeviceRegistry::default();
    let first = send(
        &mut state,
        &mut devices,
        sample(5, PointerDeviceKind::Stylus, true, NativePenChange::Begin),
    );
    let second = send(
        &mut state,
        &mut devices,
        sample(6, PointerDeviceKind::Stylus, true, NativePenChange::Begin),
    );
    assert_ne!(first[0].device, second[0].device);
    let inverted = send(
        &mut state,
        &mut devices,
        sample(
            5,
            PointerDeviceKind::InvertedStylus,
            true,
            NativePenChange::Sample,
        ),
    );
    assert_eq!(
        inverted.iter().map(|e| e.phase).collect::<Vec<_>>(),
        [PointerPhase::Cancel, PointerPhase::Exit, PointerPhase::Down]
    );
    assert_eq!(inverted[0].device, first[0].device);
    assert_eq!(inverted[0].kind, PointerDeviceKind::Stylus);
    assert_eq!(inverted[2].kind, PointerDeviceKind::InvertedStylus);
    assert_ne!(inverted[2].device, first[0].device);
    assert_ne!(inverted[2].device, second[0].device);
    let other = send(
        &mut state,
        &mut devices,
        sample(6, PointerDeviceKind::Stylus, true, NativePenChange::Sample),
    );
    assert_eq!(other[0].device, second[0].device);
    let cancel = send(
        &mut state,
        &mut devices,
        sample(
            5,
            PointerDeviceKind::InvertedStylus,
            false,
            NativePenChange::Cancel,
        ),
    );
    assert_eq!(
        cancel.iter().map(|e| e.phase).collect::<Vec<_>>(),
        [PointerPhase::Cancel, PointerPhase::Exit]
    );
    assert!(
        send(
            &mut state,
            &mut devices,
            sample(
                5,
                PointerDeviceKind::InvertedStylus,
                false,
                NativePenChange::Cancel
            )
        )
        .is_empty()
    );
    assert_eq!(state.contacts.len(), 1);
}

#[test]
fn pen_focus_reset_and_invalid_motion_cannot_synthesize_a_stroke() {
    let mut state = PenInputState::default();
    let mut devices = PointerDeviceRegistry::default();
    let mut event = sample(7, PointerDeviceKind::Stylus, true, NativePenChange::Sample);
    assert!(send(&mut state, &mut devices, event).is_empty());
    event.change = NativePenChange::Begin;
    let down = send(&mut state, &mut devices, event);
    assert_eq!(down[0].phase, PointerPhase::Down);
    let cancelled = decode(state.cancel(metrics()));
    assert_eq!(
        cancelled.iter().map(|e| e.phase).collect::<Vec<_>>(),
        [PointerPhase::Cancel, PointerPhase::Exit]
    );
    assert!(state.cancel(metrics()).is_empty());
    event.change = NativePenChange::Sample;
    assert!(send(&mut state, &mut devices, event).is_empty());
    event.change = NativePenChange::Begin;
    let next = send(&mut state, &mut devices, event);
    assert_ne!(next[0].device, down[0].device);
    event.change = NativePenChange::Sample;
    event.position.x = f64::NAN;
    assert!(send(&mut state, &mut devices, event).is_empty());
    event.sample.in_contact = Some(false);
    let up = send(&mut state, &mut devices, event);
    assert_eq!(up[0].phase, PointerPhase::Up);
    assert_eq!(up[0].position, next[0].position);
}

#[test]
fn unknown_or_excess_pen_samples_do_not_alias_or_allocate_unbounded_state() {
    let mut state = PenInputState::default();
    let mut devices = PointerDeviceRegistry::default();
    let mut unknown = sample(0, PointerDeviceKind::Mouse, false, NativePenChange::Sample);
    assert!(send(&mut state, &mut devices, unknown).is_empty());
    unknown.sample.kind = PointerDeviceKind::Stylus;
    unknown.sample.in_contact = None;
    assert!(send(&mut state, &mut devices, unknown).is_empty());
    for token in 1..=32 {
        assert_eq!(
            send(
                &mut state,
                &mut devices,
                sample(
                    token,
                    PointerDeviceKind::Stylus,
                    false,
                    NativePenChange::Sample
                )
            )
            .len(),
            1
        );
    }
    assert!(
        send(
            &mut state,
            &mut devices,
            sample(
                33,
                PointerDeviceKind::Stylus,
                false,
                NativePenChange::Sample
            )
        )
        .is_empty()
    );
    assert_eq!(state.contacts.len(), 32);
    assert_eq!(state.cancel(metrics()).len(), 32);
    assert!(state.contacts.is_empty());
    assert_eq!(
        send(
            &mut state,
            &mut devices,
            sample(
                33,
                PointerDeviceKind::Stylus,
                false,
                NativePenChange::Sample
            )
        )
        .len(),
        1
    );
}

//! Replay the visibility/retention options in Flutter's original order.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, Placeholder, RawPointerEvent,
    ScrollController, SliverToBoxAdapter, SliverVisibility, StatefulBuilder, Text, TickerMode,
    Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};
const FONT: &str = "Pinned FlutterTest for sliver visibility matrix";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Drop,
    All,
    NoSemantics,
    NoInput,
    Size,
    Animation,
    State,
}

impl Mode {
    fn keeps_space(self) -> bool {
        matches!(
            self,
            Self::All | Self::NoSemantics | Self::NoInput | Self::Size
        )
    }
}

fn tap(runtime: &mut Runtime, sequence: u64, position: Offset, time: Instant) {
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            sequence,
            1,
            PointerDeviceKind::Touch,
            buttons,
            position,
            phase,
            time,
        ));
    }
}

#[test]
fn sliver_visibility_replays_the_original_state_paint_semantics_and_tap_matrix() {
    use Mode::{All, Animation, Drop, NoInput, NoSemantics, Size as MaintainedSize, State};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Pinned FlutterTest font unavailable; skipping this font-backed matrix");
        return;
    };
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    let observed_ticker = Rc::new(Cell::new(None));
    let taps = Rc::new(Cell::new(0));
    let current_setter = Rc::new(RefCell::new(None::<incular_widgets::StateSetter>));
    let controller = ScrollController::new();
    let child = {
        let read = Rc::clone(&observed_ticker);
        let setter_slot = Rc::clone(&current_setter);
        let inner = Widget::from(StatefulBuilder::new(move |context, setter| {
            *setter_slot.borrow_mut() = Some(setter);
            let ticker = TickerMode::of(context);
            read.set(Some(ticker));
            Text::new(format!("a {ticker}"))
                .style(TextStyle::new().font_size(14.).font_family(FONT))
                .text_direction(TextDirection::Rtl)
                .into()
        }))
        .with_key("ticker target");
        let taps = Rc::clone(&taps);
        Widget::from(GestureDetector::new(inner).on_tap(move || taps.set(taps.get() + 1)))
    };
    let scene = |visible, mode: Mode, replacement| {
        let sliver = SliverVisibility::new(visible, SliverToBoxAdapter::new(child.clone()))
            .maintain_state(mode != Drop)
            .maintain_animation(!matches!(mode, Drop | State))
            .maintain_size(mode.keeps_space())
            .maintain_interactivity(matches!(mode, All | NoSemantics))
            .maintain_semantics(matches!(mode, All | NoInput));
        let sliver = if replacement {
            sliver.replacement_sliver(SliverToBoxAdapter::new(
                Widget::from(Placeholder::new()).with_key("replacement"),
            ))
        } else {
            sliver
        };
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([Box::new(sliver) as Box<dyn incular_widgets::Sliver>])
                .controller(controller.clone()),
        )
        .into()
    };

    let mut runtime = Runtime::new(scene(true, Drop, false)).unwrap();
    let root = runtime.tree().root().unwrap();
    let start = Instant::now();
    let mut last_id = None;
    let mut last_setter = None::<incular_widgets::StateSetter>;
    let mut remounts = Vec::new();

    for (step, (visible, mode, replacement)) in [
        (true, Drop, false),
        (false, Drop, false),
        (false, Drop, true),
        (true, Drop, true),
        (true, All, false),
        (false, All, false),
        (false, All, true),
        (false, NoSemantics, false),
        (false, NoInput, false),
        (false, MaintainedSize, false),
        (false, Animation, false),
        (false, State, false),
        (true, State, false),
        (false, State, false),
        (true, State, false),
        (false, State, false),
        (false, Drop, false),
        (true, Drop, false),
        (false, Drop, false),
        (true, Drop, false),
    ]
    .into_iter()
    .enumerate()
    {
        let at = start + Duration::from_millis(step as u64 * 48);
        if step != 0 {
            runtime
                .schedule_update(root, scene(visible, mode, replacement))
                .unwrap();
        }
        let (paint, _) = runtime
            .run_frame_at(Constraints::tight(WINDOW), at)
            .unwrap();
        let tree = runtime.tree();
        let current = tree.element_with_key(&"ticker target".into());
        if let Some(previous) = last_setter.take() {
            assert_eq!(
                previous.is_mounted(),
                current.is_some() && current == last_id,
                "state lease step {step}",
            );
        }
        let is_mounted = visible || mode != Drop;
        let use_replacement = !visible && mode == Drop && replacement;
        assert_eq!(current.is_some(), is_mounted, "mount step {step}");
        if is_mounted {
            last_setter = current_setter.borrow().clone();
            assert_eq!(
                observed_ticker.get(),
                Some(visible || mode != State),
                "ticker step {step}"
            );
            if current != last_id {
                remounts.push(step);
            }
        }
        last_id = current;
        assert_eq!(
            tree.element_with_key(&"replacement".into()).is_some(),
            use_replacement,
            "replacement step {step}"
        );
        let owns_size = visible || mode.keeps_space();
        let expected_extent = if use_replacement {
            400.
        } else if owns_size {
            14.
        } else {
            0.
        };
        assert_eq!(
            controller.content_extent(),
            expected_extent,
            "extent step {step}"
        );
        assert_eq!(
            paint
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::GlyphRun { .. })),
            visible,
            "glyph paint step {step}",
        );
        assert_eq!(
            paint.commands().iter().any(|command| matches!(
                command,
                PaintCommand::StrokePath { .. } | PaintCommand::FillPath { .. }
            )),
            use_replacement,
            "replacement paint step {step}",
        );
        assert_eq!(
            tree.semantics()
                .iter()
                .filter(|(_, node)| node.label.as_deref() == Some("a true"))
                .count(),
            usize::from(visible || matches!(mode, All | NoInput)),
            "semantics step {step}",
        );
        assert!(
            !tree
                .semantics()
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("a false"))
        );
        if owns_size {
            let bounds = tree.element_bounds(current.unwrap()).unwrap();
            assert_eq!(bounds.size, Size::new(800., 14.), "box step {step}");
        }
        let before = taps.get();
        tap(
            &mut runtime,
            step as u64 + 1,
            Offset::new(400., 7.),
            at + Duration::from_millis(16),
        );
        assert_eq!(
            taps.get() - before,
            usize::from(visible || matches!(mode, All | NoSemantics)),
            "tap step {step}"
        );
    }
    assert_eq!(
        remounts,
        [0, 3, 4, 10, 11, 17, 19],
        "Flutter state creation boundaries"
    );
}

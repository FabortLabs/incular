//! Mounted paint and hit order after atomic manual overlay insertion.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayInsertError, OverlayInsertPosition};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{Builder, GestureDetector, Stack, Widget, internal::Key};

const BASE: Color = Color::rgba(20, 40, 60, 255);
const NEW1: Color = Color::rgba(70, 90, 110, 255);
const NEW2: Color = Color::rgba(120, 140, 160, 255);
const TOP: Color = Color::rgba(170, 190, 210, 255);

fn entry(name: &'static str, color: Color, taps: &Rc<RefCell<Vec<&'static str>>>) -> OverlayEntry {
    let taps = taps.clone();
    let content: Widget = GestureDetector::new(Widget::box_(Size::new(40., 40.), color))
        .on_tap(move || taps.borrow_mut().push(name))
        .into();
    OverlayEntry::new(content.with_key(name))
}

fn frame(runtime: &mut Runtime) -> Vec<Color> {
    let (list, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } if [BASE, NEW1, NEW2, TOP].contains(color) => {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn mounted_batch_order_and_hits_follow_top_above_and_below() {
    for (mode, expected, top_name) in [
        ("top", vec![BASE, NEW1, NEW2], "new 2"),
        ("below", vec![NEW1, NEW2, BASE], "base"),
        ("above", vec![BASE, NEW1, NEW2, TOP], "top"),
    ] {
        let overlay = Overlay::new();
        let taps = Rc::new(RefCell::new(Vec::new()));
        let base = overlay.insert(entry("base", BASE, &taps));
        if mode == "above" {
            overlay.insert(entry("top", TOP, &taps));
        }
        let host = Builder::new({
            let overlay = overlay.clone();
            move |_| Stack::new(overlay.entries().into_iter().map(|entry| entry.child)).into()
        });
        let mut runtime = Runtime::new(host.into()).unwrap();
        let old = frame(&mut runtime);
        assert_eq!(
            old,
            if mode == "above" {
                vec![BASE, TOP]
            } else {
                vec![BASE]
            }
        );
        let base_key = Key::from("base");
        let original_base = runtime.tree().element_with_key(&base_key).unwrap();

        let position = match mode {
            "top" => OverlayInsertPosition::Top,
            "below" => OverlayInsertPosition::Below(base),
            "above" => OverlayInsertPosition::Above(base),
            _ => unreachable!(),
        };
        overlay
            .try_insert_all(
                position,
                [entry("new 1", NEW1, &taps), entry("new 2", NEW2, &taps)],
            )
            .unwrap();
        assert_eq!(frame(&mut runtime), expected);
        assert_eq!(
            runtime.tree().element_with_key(&base_key),
            Some(original_base)
        );

        let point =
            runtime.tree().element_bounds(original_base).unwrap().origin + Offset::new(5., 5.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithId {
                pointer: 1,
                phase,
                position: point,
            });
        }
        assert_eq!(&*taps.borrow(), &[top_name]);

        // A rejected group leaves both the current frame and the otherwise
        // detached first entry alone, even when the invalid item is last.
        let candidate = entry("candidate", NEW1, &taps);
        let already_visible = overlay.entries().last().cloned().unwrap();
        assert_eq!(
            overlay.try_insert_all(
                OverlayInsertPosition::Top,
                [candidate.clone(), already_visible]
            ),
            Err(OverlayInsertError::AlreadyInTarget),
        );
        assert_eq!(frame(&mut runtime), expected);
        assert_eq!(
            Overlay::new().try_insert(candidate.clone()),
            Ok(candidate.id())
        );
    }
}

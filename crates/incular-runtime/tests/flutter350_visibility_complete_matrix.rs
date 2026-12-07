use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_semantics::SemanticActionKind;
use incular_widgets::{
    Builder, Center, GestureDetector, Placeholder, SizedBox, Text, TextStyle, TickerMode,
    Visibility, Widget, internal::Key,
};

const STATE: u8 = 1;
const ANIMATE: u8 = 2;
const KEEP_SIZE: u8 = 4;
const POINTER: u8 = 8;
const SEMANTICS: u8 = 16;
const ALL: u8 = STATE | ANIMATE | KEEP_SIZE | POINTER | SEMANTICS;

#[derive(Clone, Copy)]
struct Step {
    center: bool,
    show: bool,
    replacement: bool,
    options: u8,
    new_child: bool,
}

#[test]
fn original_visibility_matrix_routes_paint_semantics_hits_tickers_and_state() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    let font_family = "Visibility full matrix Ahem";
    incular_text::register_application_font_as(font_family, std::fs::read(font).unwrap());
    let style = TextStyle::new()
        .font_family(font_family)
        .font_size(14.)
        .height(Some(1.));
    let reader = Key::from("ticker reader");
    let placeholder = Key::from("replacement placeholder");
    let visible_box = Key::from("visible box");
    let last_ticker = Rc::new(Cell::new(true));
    let observed = last_ticker.clone();
    let count = Rc::new(Cell::new(0));
    let tapped = count.clone();
    let child: Widget = GestureDetector::new(
        Widget::from(Builder::new(move |context| {
            let tick = TickerMode::of(context);
            observed.set(tick);
            Text::new(if tick { "a true" } else { "a false" })
                .style(style.clone())
                .text_direction(TextDirection::Rtl)
                .into()
        }))
        .with_key(reader.clone()),
    )
    .on_tap(move || tapped.set(tapped.get() + 1))
    .into();

    let scene = |step: Step| {
        let has = |flag| step.options & flag != 0;
        let mut widget = Visibility::new(child.clone())
            .visible(step.show)
            .maintain_state(has(STATE))
            .maintain_animation(has(ANIMATE))
            .maintain_size(has(KEEP_SIZE))
            .maintain_interactivity(has(POINTER))
            .maintain_semantics(has(SEMANTICS));
        if step.replacement {
            widget =
                widget.replacement(Widget::from(Placeholder::new()).with_key(placeholder.clone()));
        }
        let view = Widget::from(widget).with_key(visible_box.clone());
        let view = if step.center {
            Center::new(view).into()
        } else {
            view
        };
        SizedBox::expand().child(view).into()
    };

    let cases = [
        Step {
            center: false,
            show: true,
            replacement: false,
            options: 0,
            new_child: true,
        },
        Step {
            center: false,
            show: false,
            replacement: false,
            options: 0,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: 0,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: true,
            options: 0,
            new_child: false,
        },
        Step {
            center: true,
            show: true,
            replacement: true,
            options: 0,
            new_child: true,
        },
        Step {
            center: true,
            show: true,
            replacement: false,
            options: ALL,
            new_child: true,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: ALL,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: ALL & !SEMANTICS,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: ALL & !POINTER,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: STATE | ANIMATE | KEEP_SIZE,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: STATE | ANIMATE,
            new_child: true,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: STATE,
            new_child: true,
        },
        Step {
            center: true,
            show: true,
            replacement: false,
            options: STATE,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: STATE,
            new_child: false,
        },
        Step {
            center: true,
            show: true,
            replacement: false,
            options: STATE,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: STATE,
            new_child: false,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: 0,
            new_child: false,
        },
        Step {
            center: true,
            show: true,
            replacement: false,
            options: 0,
            new_child: true,
        },
        Step {
            center: true,
            show: false,
            replacement: false,
            options: 0,
            new_child: false,
        },
        Step {
            center: true,
            show: true,
            replacement: false,
            options: 0,
            new_child: true,
        },
    ];
    let size = Size::new(800., 600.);
    let bounds = Constraints::tight(size);
    let mut runtime = Runtime::new(scene(cases[0])).unwrap();
    let _semantics = runtime.ensure_semantics();
    let root = runtime.tree().root().unwrap();
    let mut previous_child = None;
    for (index, step) in cases.into_iter().enumerate() {
        if index != 0 {
            runtime.schedule_update(root, scene(step)).unwrap();
        }
        let (list, _) = runtime.run_frame(bounds).unwrap();
        let has = |flag| step.options & flag != 0;
        let tree = runtime.tree();
        let child = tree.element_with_key(&reader);
        let child_present = step.show || has(STATE);
        let placeholder_present = !step.show && step.replacement;
        assert_eq!(child.is_some(), child_present, "step {index}");
        assert_eq!(
            tree.element_with_key(&placeholder).is_some(),
            placeholder_present,
            "step {index}"
        );
        if child_present {
            assert_eq!(
                (child != previous_child),
                step.new_child,
                "step {index}: retained state identity"
            );
            assert_eq!(
                last_ticker.get(),
                step.show || has(ANIMATE),
                "step {index}: inherited ticker"
            );
        }
        previous_child = child;
        let v = tree.element_with_key(&visible_box).unwrap();
        let area = tree.element_bounds(v).unwrap();
        let expected = if !step.center || placeholder_present {
            size
        } else if step.show || has(KEEP_SIZE) {
            Size::new(84., 14.)
        } else {
            Size::ZERO
        };
        assert_eq!(area.size, expected, "step {index}: layout");

        let list = list.expanded();
        let glyphs = list
            .commands()
            .iter()
            .any(|p| matches!(p, PaintCommand::GlyphRun { .. }));
        let path = list.commands().iter().any(|p| {
            matches!(
                p,
                PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. }
            )
        });
        assert_eq!(glyphs, step.show, "step {index}: text paint");
        assert_eq!(path, placeholder_present, "step {index}: placeholder paint");
        let exposed = step.show || has(SEMANTICS);
        let semantics = tree.semantics();
        let label = semantics
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("a true"));
        assert_eq!(label.is_some(), exposed, "step {index}: text semantics");
        let action = semantics
            .iter()
            .any(|(_, node)| node.actions.contains(&SemanticActionKind::Activate));
        assert_eq!(
            action,
            exposed && (step.show || has(POINTER)),
            "step {index}: semantic tap"
        );
        let before = count.get();
        let at = area.origin + Offset::new(area.size.width * 0.5, area.size.height * 0.5);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: at,
            });
        }
        assert_eq!(
            count.get() - before,
            u32::from(step.show || has(POINTER)),
            "step {index}: pointer tap"
        );
    }
}

#[test]
fn global_child_identity_survives_a_retention_wrapper_change_in_one_build() {
    use incular_widgets::GlobalKey;
    let global = GlobalKey::new();
    let child = Widget::from(SizedBox::square(12.)).with_key(global);
    let scene = |variant| match variant {
        0 => Visibility::new(child.clone()).into(),
        1 => Visibility::maintain(child.clone()).into(),
        2 => Visibility::new(child.clone())
            .maintain_state(true)
            .maintain_animation(true)
            .into(),
        _ => Visibility::new(child.clone()).visible(false).into(),
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(0)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let key = Key::from(global);
    let original = runtime.tree().element_with_key(&key).unwrap();
    for variant in [1, 2, 0] {
        runtime.schedule_update(root, scene(variant)).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(original));
    }
    runtime.schedule_update(root, scene(3)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(runtime.tree().element_with_key(&key).is_none());
    runtime.schedule_update(root, scene(0)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_ne!(runtime.tree().element_with_key(&key).unwrap(), original);
}

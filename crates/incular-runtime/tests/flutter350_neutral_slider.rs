use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::{Runtime, Signal};
use incular_semantics::{Role, SemanticAction, SemanticNode};
use incular_widgets::{Builder, Center, Directionality, Semantics, SizedBox, TextDirection};

const SLIDER: Size = Size {
    width: 200.,
    height: 36.,
};

fn pump(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 240.)))
        .unwrap();
}

fn fixture(initial: f64) -> (Runtime, Signal<f64>) {
    let value = Signal::new(initial);
    let fixture = {
        let value = value.clone();
        Builder::new(move |_| {
            let current = value.get();
            let up = (current + 0.1).clamp(0., 1.);
            let down = (current - 0.1).clamp(0., 1.);
            let percent = |value: f64| format!("{}%", (value * 100.).round());
            let control = Semantics::new(SizedBox::from_size(SLIDER))
                .role(Role::Slider)
                .value(percent(current))
                .increased_value(percent(up))
                .decreased_value(percent(down))
                .on_increase({
                    let value = value.clone();
                    move || {
                        value.set(up);
                    }
                })
                .on_decrease({
                    let value = value.clone();
                    move || {
                        value.set(down);
                    }
                });
            Directionality::new(TextDirection::Ltr, Center::new(control)).into()
        })
    };
    let mut runtime = Runtime::new(fixture.into()).unwrap();
    pump(&mut runtime);
    (runtime, value)
}

fn slider(runtime: &Runtime) -> &SemanticNode {
    runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.role == Role::Slider).then_some(node))
        .expect("one inherited slider semantic node")
}

fn read(runtime: &Runtime) -> [&str; 3] {
    let node = slider(runtime);
    [
        node.value.as_deref().unwrap(),
        node.state.increased_value.as_deref().unwrap(),
        node.state.decreased_value.as_deref().unwrap(),
    ]
}

#[test]
fn design_neutral_slider_child_keeps_geometry_and_semantic_next_and_previous_values() {
    let (mut runtime, value) = fixture(0.5);
    assert_eq!(slider(&runtime).bounds.size, SLIDER);
    assert_eq!(read(&runtime), ["50%", "60%", "40%"]);

    assert!(value.set(0.));
    pump(&mut runtime);
    assert_eq!(read(&runtime), ["0%", "10%", "0%"]);
    assert!(value.set(1.));
    pump(&mut runtime);
    assert_eq!(read(&runtime), ["100%", "100%", "90%"]);
}

#[test]
fn design_neutral_slider_uses_the_mounted_semantics_callbacks_to_step_and_clamp() {
    for (initial, action, expected, text) in [
        (0.5, SemanticAction::Increment, 0.6, "60%"),
        (0.5, SemanticAction::Decrement, 0.4, "40%"),
        (0.95, SemanticAction::Increment, 1., "100%"),
        (0.05, SemanticAction::Decrement, 0., "0%"),
    ] {
        let (mut runtime, value) = fixture(initial);
        let id = slider(&runtime).id;
        assert!(runtime.dispatch_semantic_action(id, action));
        pump(&mut runtime);
        assert!((value.get() - expected).abs() <= 0.001);
        assert_eq!(slider(&runtime).id, id);
        assert_eq!(read(&runtime)[0], text);
    }
}

//! The example in the `AGENTS.md` that `cargo incular new` writes, compiled and
//! run as it stands there.

use incular::material_prelude::*;

fn counter(count: &Signal<u32>) -> Widget {
    Column::new(widgets![
        count.watch(|n| Text::new(format!("Count: {n}"))),
        FilledButton::new("Add").on_pressed(count.update_with(|n| *n += 1)),
    ])
    .spacing(12.0)
    .into()
}

#[test]
fn add_button_counts() {
    let count = Signal::new(0);
    let state = count.clone();
    let mut app = Application::new(move |_cx| MaterialApp::new(counter(&state)).into()).unwrap();
    // Simulated input waits for the app, so send it from another thread.
    let simulation = app.simulation();
    let click = std::thread::spawn(move || simulation.click("Add"));
    while !click.is_finished() {
        app.process_simulation_requests();
    }
    click.join().unwrap().unwrap();
    assert_eq!(count.get_untracked(), 1);
}

#[test]
fn guide_shows_this_example() {
    let guide = include_str!("../../../tools/incular-cli/src/templates/AGENTS.md");
    let (_, rest) = guide.split_once("```rust\n").expect("a Rust example");
    let (example, _) = rest.split_once("```").expect("a closed example");
    assert!(
        include_str!("agents_guide.rs").contains(example),
        "the example in AGENTS.md differs from the one tested here"
    );
}

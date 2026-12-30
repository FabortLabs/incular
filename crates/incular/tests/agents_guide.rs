//! The example in the `AGENTS.md` that `cargo incular new` writes, compiled and
//! run as it stands there.

use incular::controls_prelude::PrimaryButton;
use incular::prelude::*;

fn counter(count: &Signal<u32>) -> Widget {
    let (shown, clicked) = (count.clone(), count.clone());
    let children: Vec<Widget> = vec![
        Builder::new(move |_cx| Text::new(format!("Count: {}", shown.get())).into()).into(),
        PrimaryButton::new("Add")
            .on_click(move || clicked.update(|n| *n += 1))
            .into(),
    ];
    Column::new(children).spacing(12.0).into()
}

#[test]
fn add_button_counts() {
    use incular::testing::{TestApp, assert_matches_image};

    let count = Signal::new(0);
    let state = count.clone();
    let mut app = TestApp::new(move |_cx| counter(&state)).size(200.0, 100.0);
    app.tap("Add");
    assert_eq!(count.get_untracked(), 1);
    assert!(app.shows("Count: 1"));
    // Compares with tests/pictures/counter.png, the same on every system.
    assert_matches_image(&mut app, "counter");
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

#![allow(dead_code)]

#[path = "../main.rs"]
mod example;

use example::{STEP, Step, news, page};
use incular::{
    prelude::*,
    updates::{Progress, Started, Update, UpdateError},
};
use std::time::Instant;

#[test]
fn scenario_contract_is_valid() {
    example::example_support::assert_scenario(example::simulations::SCENARIO);
}

#[test]
fn news_is_only_what_the_user_should_know() {
    assert_eq!(news(&Started::Normally), None);
    let from = || "1.0.0".to_owned();
    for started in [
        Started::Updated { from: from() },
        Started::RolledBack { from: from() },
    ] {
        assert!(news(&started).unwrap().contains("1.0.0"));
    }
}

#[test]
fn every_step_says_what_to_do_next() {
    let mut runtime = Application::new(move |cx| page(cx, &Started::Normally))
        .unwrap()
        .into_runtime();
    let update = Update::new("2.0.0", "Faster search.", 100);
    let half = Progress {
        downloaded: 50,
        total: 100,
    };
    for (next, wanted) in [
        // A test is no package.
        (Step::Idle, "updated by nobody"),
        (Step::Checking, "Looking"),
        (Step::Newest, "Check for updates"),
        (Step::Found(update), "Install"),
        (Step::Installing(half), "50 %"),
        (Step::Ready, "Restart"),
        (
            Step::Failed(UpdateError::NoEarlierVersion),
            "no earlier version",
        ),
    ] {
        STEP.with(|step| step.set(next));
        let size = Constraints::tight(Size::new(560., 600.));
        runtime.run_frame_at(size, Instant::now()).unwrap();
        let labels: Vec<_> = runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.clone())
            .collect();
        assert!(
            labels.iter().any(|label| label.contains(wanted)),
            "no {wanted:?} in {labels:?}"
        );
    }
}

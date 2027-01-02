//! Run with cargo run -p incular-testing --example headless_gestures.
use incular_runtime::Signal;
use incular_testing::{Finder, TestApp};
use incular_widgets::{GestureDetector, HitTestBehavior, SizedBox, Widget};

fn main() {
    let opened = Signal::new(false);
    let state = opened.clone();
    let mut app = TestApp::new(move |_| {
        let state = state.clone();
        Widget::from(
            GestureDetector::new(SizedBox::expand())
                .behavior(HitTestBehavior::Opaque)
                .on_double_tap(move || {
                    state.set(true);
                }),
        )
        .with_key("details")
    })
    .size(240., 160.);
    app.double_tap(Finder::key("details"));
    assert!(opened.get_untracked());
}

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{
    AnimationController, TickerProvider, TickerProviderErrorKind,
    scheduler::{begin_frame, end_frame, transient_callback_count},
};
use incular_core::{DiagnosticLevel, time::Instant};

fn tick(time: Instant) {
    begin_frame(time);
    end_frame(time);
}

#[test]
fn single_provider_is_spent_after_the_first_ticker_even_if_it_was_disposed() {
    let provider = TickerProvider::single("Owner");
    let ticker = provider.create_ticker(|_| {}).unwrap();
    assert_eq!(provider.live_ticker_count(), 1);
    let rejected = provider.clone().create_ticker(|_| {}).unwrap_err();
    assert_eq!(rejected.kind(), TickerProviderErrorKind::SingleUse);
    assert_eq!(rejected.diagnostic().diagnostics().len(), 3);
    assert_eq!(
        rejected.diagnostic().diagnostics()[2].level(),
        DiagnosticLevel::Hint
    );
    drop(ticker);
    assert_eq!(provider.live_ticker_count(), 0);
    assert_eq!(
        provider.create_ticker(|_| {}).unwrap_err().kind(),
        TickerProviderErrorKind::SingleUse,
    );
    provider.dispose().unwrap();
    assert_eq!(
        provider.create_ticker(|_| {}).unwrap_err().kind(),
        TickerProviderErrorKind::Disposed,
    );
}

#[test]
fn failed_disposal_keeps_an_active_muted_ticker_safe_and_recoverable() {
    let provider = TickerProvider::single("MutedState");
    provider.set_frame_policy(true, false);
    let callbacks = Rc::new(Cell::new(0));
    let ticker = provider
        .create_ticker({
            let callbacks = callbacks.clone();
            move |_| callbacks.set(callbacks.get() + 1)
        })
        .unwrap();
    let time = Instant::now();
    let _future = ticker.start();
    assert_eq!(transient_callback_count(), 0);
    let error = provider.dispose().unwrap_err();
    assert_eq!(error.kind(), TickerProviderErrorKind::ActiveTicker);
    assert!(ticker.is_active());
    assert!(ticker.muted());
    assert!(error.to_string().contains("(ticker active but muted)"));
    let diagnostics = error.diagnostic().diagnostics();
    assert_eq!(diagnostics.len(), 4);
    assert_eq!(diagnostics[2].level(), DiagnosticLevel::Hint);
    assert_eq!(
        diagnostics[3].to_diagnostics_node().node_type(),
        "DiagnosticsProperty<Ticker>"
    );
    provider.set_frame_policy(false, false);
    assert_eq!(transient_callback_count(), 1);
    tick(time);
    assert_eq!(callbacks.get(), 1);
    ticker.stop();
    provider.dispose().unwrap();
    assert_eq!(transient_callback_count(), 0);
}

#[test]
fn replacing_a_controller_ticker_transfers_its_timeline_without_keeping_the_old_one() {
    let original = TickerProvider::single("Original");
    let replacement = TickerProvider::multiple("Replacement");
    let controller = AnimationController::new(Duration::from_secs(1))
        .with_vsync_provider(&original)
        .unwrap();
    let now = Instant::now();
    let _run = controller.repeat(now, false);
    tick(now);
    tick(now + Duration::from_millis(250));
    assert_eq!(controller.value(), 0.25);
    assert_eq!(transient_callback_count(), 1);
    assert_eq!(
        controller
            .resync_with_provider(&original)
            .unwrap_err()
            .kind(),
        TickerProviderErrorKind::SingleUse
    );
    assert_eq!(transient_callback_count(), 1);
    controller.resync_with_provider(&replacement).unwrap();
    assert_eq!(original.live_ticker_count(), 0);
    assert_eq!(replacement.live_ticker_count(), 1);
    original.dispose().unwrap();

    tick(now + Duration::from_millis(500));
    assert_eq!(controller.value(), 0.5);
    assert_eq!(transient_callback_count(), 1);
    controller.dispose();
    assert_eq!(transient_callback_count(), 0);
    replacement.dispose().unwrap();
}

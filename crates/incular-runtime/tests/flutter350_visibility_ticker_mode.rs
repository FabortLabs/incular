//! Visibility's inherited TickerMode value and retained child identity.
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Directionality, Text, TextDirection, TickerMode, Visibility, Widget, internal::Key,
};
use std::{cell::RefCell, rc::Rc};

fn check_visibility_ticker_mode(maintain_animation: bool) {
    const READER: Key = Key::Value(20);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::from(Builder::new({
        let observed = Rc::clone(&observed);
        move |ctx| {
            let enabled = TickerMode::of(ctx);
            observed.borrow_mut().push(enabled);
            Text::new(if enabled { "enabled" } else { "muted" }).into()
        }
    }))
    .with_key(READER);
    let build = |parent_enabled, visible| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            TickerMode::new(
                parent_enabled,
                Visibility::new(child.clone())
                    .visible(visible)
                    .maintain_state(true)
                    .maintain_animation(maintain_animation),
            ),
        ))
    };

    let mut runtime = Runtime::new(build(true, true)).unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(frame).unwrap();
    let element = runtime.tree().element_with_key(&READER).unwrap();

    let mut latest = vec![*observed.borrow().last().unwrap()];
    for (parent_enabled, visible) in [(true, false), (false, true), (true, true)] {
        let root = runtime.tree().root().unwrap();
        runtime
            .schedule_update(root, build(parent_enabled, visible))
            .unwrap();
        runtime.run_frame(frame).unwrap();
        assert_eq!(runtime.tree().element_with_key(&READER), Some(element));
        latest.push(*observed.borrow().last().unwrap());
    }
    assert_eq!(latest, [true, maintain_animation, false, true]);
    assert_eq!(
        *observed.borrow(),
        [true, false, true],
        "only notify on changes"
    );
}

#[test]
fn hidden_visibility_publishes_the_muted_ticker_mode_to_its_child() {
    check_visibility_ticker_mode(false);
}

#[test]
fn maintain_animation_still_inherits_the_outer_ticker_mode() {
    check_visibility_ticker_mode(true);
}

#[test]
fn retained_ticker_values_notifier_reports_a_force_change_once_without_a_build_subscription() {
    use incular_widgets::{SizedBox, TickerModeData};

    let reference = Rc::new(RefCell::new(None));
    let lookup_builds = Rc::new(std::cell::Cell::new(0));
    let lookup = Widget::from(Builder::new({
        let reference = reference.clone();
        let lookup_builds = lookup_builds.clone();
        move |context| {
            lookup_builds.set(lookup_builds.get() + 1);
            reference.replace(Some(TickerMode::get_values_notifier(context)));
            SizedBox::square(1.).into()
        }
    }));
    let child: Widget = TickerMode::merge(lookup).into();
    let scene = |force| {
        TickerMode::new(true, child.clone())
            .force_frames(force)
            .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let bounds = Constraints::tight(Size::new(200., 120.));
    runtime.run_frame(bounds).unwrap();
    let notifier = reference.borrow().as_ref().unwrap().clone();
    assert_eq!(notifier.value(), TickerModeData::FALLBACK);
    assert_eq!(lookup_builds.get(), 1);

    let seen = Rc::new(RefCell::new(Vec::new()));
    let _subscription = notifier.add_listener({
        let notifier = notifier.clone();
        let seen = seen.clone();
        move || seen.borrow_mut().push(notifier.value())
    });
    let root = runtime.tree().root().unwrap();
    for force in [true, true] {
        runtime.schedule_update(root, scene(force)).unwrap();
        runtime.run_frame(bounds).unwrap();
    }
    let forced = TickerModeData {
        enabled: true,
        force_frames: true,
    };
    assert_eq!(notifier.value(), forced);
    assert_eq!(*seen.borrow(), [forced]);
    assert_eq!(lookup_builds.get(), 1);
}

#[test]
fn legacy_ticker_notifier_only_reports_enabled_changes() {
    use incular_widgets::SizedBox;

    let reference = Rc::new(RefCell::new(None));
    let child = Widget::from(Builder::new({
        let reference = reference.clone();
        move |context| {
            assert!(!TickerMode::of(context));
            reference.replace(Some(TickerMode::get_notifier(context)));
            SizedBox::square(1.).into()
        }
    }));
    let mut runtime =
        Runtime::new(TickerMode::new(false, child).force_frames(true).into()).unwrap();
    let bounds = Constraints::tight(Size::new(200., 120.));
    runtime.run_frame(bounds).unwrap();
    let notifier = reference.borrow().as_ref().unwrap().clone();
    assert!(!notifier.value());

    let seen = Rc::new(RefCell::new(Vec::new()));
    let _subscription = notifier.add_listener({
        let notifier = notifier.clone();
        let seen = seen.clone();
        move || seen.borrow_mut().push(notifier.value())
    });
    let root = runtime.tree().root().unwrap();
    for (enabled, forced) in [(false, false), (true, false), (true, true)] {
        let scene = TickerMode::new(enabled, SizedBox::square(1.)).force_frames(forced);
        runtime.schedule_update(root, scene.into()).unwrap();
        runtime.run_frame(bounds).unwrap();
    }
    assert!(notifier.value());
    assert_eq!(*seen.borrow(), [true]);
}

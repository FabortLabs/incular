use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    io,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_platform::{
    AccessibilityFocus, AccessibilityMessenger, SemanticsMessageError, SemanticsService,
    message_codecs::{MessageValue, StandardMessageCodec},
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{Semantics, SizedBox, Stack, Widget};

fn find_label(runtime: &Runtime, label: &str) -> Option<SemanticNodeId> {
    runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(label))
        .map(|(id, _)| id)
}

type Messages = Rc<RefCell<Vec<(&'static str, MessageValue)>>>;

struct Host {
    messages: Messages,
    fail: bool,
}

impl AccessibilityMessenger for Host {
    type Error = io::Error;

    fn send_accessibility_message(
        &mut self,
        channel: &'static str,
        data: Vec<u8>,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        let message = StandardMessageCodec::decode_message(Some(&data)).unwrap();
        self.messages.borrow_mut().push((channel, message));
        let fail = self.fail;
        let mut first_poll = true;
        poll_fn(move |cx| {
            if fail && std::mem::take(&mut first_poll) {
                cx.waker().wake_by_ref();
                Poll::Pending
            } else if fail {
                Poll::Ready(Err(io::Error::other("Focus restoration failed")))
            } else {
                Poll::Ready(Ok(()))
            }
        })
    }
}

fn map(values: [(&str, MessageValue); 3]) -> MessageValue {
    MessageValue::Map(
        values
            .map(|(k, v)| (MessageValue::String(k.into()), v))
            .into(),
    )
}

#[derive(Clone, Copy)]
enum HostPolicy {
    Ios,
    IosCoveredBeforeDisposal,
    Web,
    Android,
    AndroidDetached,
    AndroidCoveredAfterDisposal,
    AndroidRefocusedBeforeDeadline,
}

fn verify_route_return(policy: HostPolicy, replace: bool, fail: bool) {
    let web = matches!(policy, HostPolicy::Web);
    let android = matches!(
        policy,
        HostPolicy::Android
            | HostPolicy::AndroidDetached
            | HostPolicy::AndroidCoveredAfterDisposal
            | HostPolicy::AndroidRefocusedBeforeDeadline
    );
    let remembered_item_gains = Rc::new(Cell::new(0));
    let gains = remembered_item_gains.clone();
    let keyboard_focus = incular_widgets::FocusNode::new();
    let children: [Widget; 2] = [
        Semantics::new(SizedBox::expand())
            .container(true)
            .label("Remembered screen reader item")
            .on_did_gain_accessibility_focus(move || gains.set(gains.get() + 1))
            .into(),
        incular_widgets::Focus::new(SizedBox::new().width(10.).height(10.))
            .node(keyboard_focus.clone())
            .autofocus(true)
            .into(),
    ];
    let first = Stack::new(children);
    let navigator = Navigator::new();
    navigator.push(PageRouteBuilder::new("/", first).build());
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    runtime.set_text_target_platform(if android {
        TargetPlatform::Android
    } else {
        TargetPlatform::Ios
    });
    runtime.set_browser_text_input(web);
    runtime.set_platform_semantics_enabled(true);
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let messages = Messages::default();
    let reports = Rc::new(RefCell::new(Vec::new()));
    let accessibility = AccessibilityFocus::default();
    let send = {
        let mut service = SemanticsService::new(Host {
            messages: messages.clone(),
            fail,
        });
        service.set_node_error_reporter({
            let reports = reports.clone();
            move |report| {
                let SemanticsMessageError::Send(source) = report.error else {
                    panic!("the reported error must preserve the host failure");
                };
                reports.borrow_mut().push((
                    report.node_id,
                    report.library,
                    report.context,
                    source.to_string(),
                ));
            }
        });
        let service = RefCell::new(service);
        let weak_outlet = Rc::downgrade(&outlet);
        let reports = reports.clone();
        move |id| {
            assert!(weak_outlet.upgrade().unwrap().try_borrow_mut().is_ok());
            let mut service = service.borrow_mut();
            let mut result = std::pin::pin!(service.restore_route_focus(id));
            let mut cx = Context::from_waker(Waker::noop());
            if fail {
                assert!(result.as_mut().poll(&mut cx).is_pending());
                assert!(reports.borrow().is_empty());
                assert!(matches!(result.as_mut().poll(&mut cx), Poll::Ready(Err(_))));
            } else {
                assert!(matches!(result.as_mut().poll(&mut cx), Poll::Ready(Ok(()))));
            }
        }
    };
    if android {
        outlet
            .borrow_mut()
            .bind_android_accessibility_focus(&accessibility, send);
    } else {
        outlet
            .borrow_mut()
            .bind_ios_accessibility_focus(&accessibility, send);
    }
    let report = |id| {
        let bytes = StandardMessageCodec::encode_message(&map([
            ("type", MessageValue::String("didGainFocus".into())),
            ("nodeId", MessageValue::Int(id)),
            ("data", MessageValue::Null),
        ]))
        .unwrap()
        .unwrap();
        assert!(accessibility.handle_message(&bytes).unwrap());
    };
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(320., 240.));
    let start = Instant::now();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(ms),
        )
        .unwrap();
    };
    present(&mut runtime, 1);
    assert!(keyboard_focus.has_primary_focus());
    let original = find_label(&runtime, "Remembered screen reader item").unwrap();
    assert!(runtime.dispatch_semantic_action(original, SemanticAction::DidGainAccessibilityFocus));
    report(5);
    assert_eq!(remembered_item_gains.get(), 1);
    assert!(keyboard_focus.has_primary_focus());

    navigator.push(
        PageRouteBuilder::new(
            "/dialog",
            Semantics::new(SizedBox::expand())
                .container(true)
                .label("Dialog subtree"),
        )
        .build(),
    );
    present(&mut runtime, 10);
    present(&mut runtime, 400);
    assert!(find_label(&runtime, "Dialog subtree").is_some());
    assert!(!keyboard_focus.has_primary_focus());
    report(9);

    if replace {
        assert!(
            navigator
                .replace(PageRouteBuilder::new("/replacement", SizedBox::expand()).build())
                .is_some()
        );
    } else {
        assert!(navigator.pop().is_some());
    }
    present(&mut runtime, 500);
    assert!(
        messages.borrow().is_empty(),
        "do not send while the dialog exits"
    );
    if android {
        std::thread::sleep(Duration::from_millis(320));
        runtime.process_runtime_work();
        assert!(
            messages.borrow().is_empty(),
            "the delay does not start at pop"
        );
    }
    let cover_with_new_route = || {
        navigator.push(
            PageRouteBuilder::new(
                "/new",
                Semantics::new(SizedBox::expand())
                    .container(true)
                    .label("Current screen reader item"),
            )
            .build(),
        );
        report(17);
    };
    if matches!(policy, HostPolicy::IosCoveredBeforeDisposal) {
        cover_with_new_route();
        present(&mut runtime, 550);
        present(&mut runtime, 950);
        assert!(find_label(&runtime, "Current screen reader item").is_some());
        assert!(
            messages.borrow().is_empty(),
            "never request focus for the covered screen when the old route disposes"
        );
        return;
    }
    let disposal = Instant::now();
    present(&mut runtime, 900);
    assert!(find_label(&runtime, "Dialog subtree").is_none());
    if replace {
        assert!(messages.borrow().is_empty(), "replacing is not returning");
        assert!(!keyboard_focus.has_primary_focus());
        return;
    }
    assert!(find_label(&runtime, "Remembered screen reader item").is_some());
    assert!(keyboard_focus.has_primary_focus());
    // A platform request is neither a synthetic input-focus change nor
    // a second DidGain notification. It must be sent to the accessibility
    // host, which may independently acknowledge focus later.
    assert_eq!(remembered_item_gains.get(), 1);
    assert_eq!(messages.borrow().len(), usize::from(!web && !android));
    if matches!(policy, HostPolicy::AndroidDetached) {
        outlet.borrow_mut().unbind_accessibility_focus();
        std::thread::sleep(Duration::from_millis(340));
        runtime.process_runtime_work();
        assert!(
            messages.borrow().is_empty(),
            "a detached host cannot receive delayed focus"
        );
        return;
    }
    if matches!(policy, HostPolicy::AndroidCoveredAfterDisposal) {
        cover_with_new_route();
        present(&mut runtime, 950);
        assert!(find_label(&runtime, "Current screen reader item").is_some());
        std::thread::sleep(Duration::from_millis(340));
        runtime.process_runtime_work();
        assert!(
            messages.borrow().is_empty(),
            "a timer for the covered old route cannot steal focus on the new route"
        );
        return;
    }
    if matches!(policy, HostPolicy::AndroidRefocusedBeforeDeadline) {
        report(17);
        std::thread::sleep(Duration::from_millis(340));
        runtime.process_runtime_work();
        assert!(
            messages.borrow().is_empty(),
            "a newer host focus report on the current route supersedes the timer"
        );
        return;
    }
    if android {
        while messages.borrow().is_empty() {
            assert!(
                disposal.elapsed() < Duration::from_secs(5),
                "host was not woken"
            );
            std::thread::sleep(Duration::from_millis(5));
            runtime.process_runtime_work();
        }
        assert!(disposal.elapsed() >= Duration::from_millis(300));
    }
    present(&mut runtime, 901);
    if web {
        assert!(messages.borrow().is_empty());
    } else {
        assert_eq!(
            *messages.borrow(),
            [(
                "flutter/accessibility",
                map([
                    ("type", MessageValue::String("focus".into())),
                    ("data", MessageValue::Map(Vec::new())),
                    ("nodeId", MessageValue::Int(5)),
                ])
            )]
        );
    }
    if fail {
        assert_eq!(
            *reports.borrow(),
            [(
                5,
                "widgets library",
                "while restoring focus in the navigator",
                "Focus restoration failed".to_owned(),
            )]
        );
    } else {
        assert!(reports.borrow().is_empty());
    }
}

#[test]
fn ios_pop_restores_the_saved_semantic_node_after_dialog_disposal() {
    verify_route_return(HostPolicy::Ios, false, false);
}

#[test]
fn browser_pop_does_not_send_a_native_focus_request() {
    verify_route_return(HostPolicy::Web, false, false);
}

#[test]
fn route_replacement_does_not_restore_through_the_uncovered_route() {
    verify_route_return(HostPolicy::Ios, true, false);
}

#[test]
fn ios_focus_restore_reports_the_asynchronous_transport_error_once() {
    verify_route_return(HostPolicy::Ios, false, true);
}

#[test]
fn android_waits_an_additional_300_ms_and_does_not_require_a_frame_to_deliver() {
    verify_route_return(HostPolicy::Android, false, false);
}

#[test]
fn detaching_the_android_host_drops_its_pending_focus_request() {
    verify_route_return(HostPolicy::AndroidDetached, false, false);
}

#[test]
fn ios_suppresses_the_old_return_focus_when_the_target_is_covered_before_disposal() {
    verify_route_return(HostPolicy::IosCoveredBeforeDisposal, false, false);
}

#[test]
fn android_cancels_a_pending_focus_timer_when_the_target_is_covered_again() {
    verify_route_return(HostPolicy::AndroidCoveredAfterDisposal, false, false);
}

#[test]
fn android_drops_a_pending_focus_timer_after_the_current_route_refocuses() {
    verify_route_return(HostPolicy::AndroidRefocusedBeforeDeadline, false, false);
}

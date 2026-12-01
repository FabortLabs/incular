#![cfg(debug_assertions)]

use std::sync::{Arc, Mutex};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::{RenderDebugFlags, Runtime};
use incular_widgets::{Padding, Widget};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

#[derive(Default)]
struct LayoutCall {
    widget: String,
    cached: bool,
}

impl Visit for LayoutCall {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "widget" {
            self.widget = value.to_owned();
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        if field.name() == "cached" {
            self.cached = value;
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
}

#[derive(Default)]
struct TraceLog {
    calls: Vec<LayoutCall>,
    active: Vec<Id>,
    max_depth: usize,
    exits: usize,
}

struct Trace(Arc<Mutex<TraceLog>>);

impl Subscriber for Trace {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.name() == "incular.render.layout"
    }

    fn new_span(&self, attributes: &Attributes<'_>) -> Id {
        let mut call = LayoutCall::default();
        attributes.record(&mut call);
        let mut log = self.0.lock().unwrap();
        log.calls.push(call);
        Id::from_u64(log.calls.len() as u64)
    }

    fn enter(&self, span: &Id) {
        let mut log = self.0.lock().unwrap();
        log.active.push(span.clone());
        log.max_depth = log.max_depth.max(log.active.len());
    }

    fn exit(&self, span: &Id) {
        let mut log = self.0.lock().unwrap();
        assert_eq!(log.active.pop().as_ref(), Some(span));
        log.exits += 1;
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}
}

#[test]
fn layout_debug_traces_cover_real_nested_and_cached_calls_only_in_the_enabled_view() {
    let mut runtime =
        Runtime::new(Padding::all(5., Widget::box_(Size::new(20., 20.), Color::BLACK)).into())
            .unwrap();
    let mut other = Runtime::new(Widget::box_(Size::new(20., 20.), Color::BLACK)).unwrap();
    let log = Arc::new(Mutex::new(TraceLog::default()));
    let frame = |view: &mut Runtime, dimension| {
        view.run_frame(Constraints::tight(Size::new(dimension, dimension)))
            .unwrap();
    };
    tracing::subscriber::with_default(Trace(log.clone()), || {
        frame(&mut runtime, 40.);
        assert!(!runtime.frame_requested());
        assert!(log.lock().unwrap().calls.is_empty());

        runtime.set_debug_profile_layouts(true);
        assert!(runtime.debug_profile_layouts_enabled());
        assert!(!runtime.frame_requested());
        assert_eq!(
            runtime
                .try_assert_all_render_vars_unset("ERROR")
                .unwrap_err()
                .flags,
            RenderDebugFlags::PROFILE_LAYOUTS
        );
        assert!(other.debug_assert_all_render_vars_unset("ERROR"));
        frame(&mut other, 40.);
        assert!(log.lock().unwrap().calls.is_empty());

        frame(&mut runtime, 60.);
        let updated = {
            let log = log.lock().unwrap();
            assert!(
                log.calls
                    .iter()
                    .any(|call| call.widget == "Padding" && !call.cached)
            );
            assert!(log.max_depth >= 2);
            assert!(log.active.is_empty());
            assert_eq!(log.exits, log.calls.len());
            log.calls.len()
        };
        frame(&mut runtime, 60.);
        let cached = {
            let log = log.lock().unwrap();
            assert!(log.calls.len() > updated);
            assert!(log.calls[updated..].iter().all(|call| call.cached));
            assert!(log.active.is_empty());
            assert_eq!(log.exits, log.calls.len());
            log.calls.len()
        };

        runtime.set_debug_profile_layouts(false);
        assert!(runtime.debug_assert_all_render_vars_unset("ERROR"));
        assert!(!runtime.frame_requested());
        frame(&mut runtime, 80.);
        assert_eq!(log.lock().unwrap().calls.len(), cached);
    });
}

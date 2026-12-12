use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::{Application, Runtime};
use incular_text::TextEditingController;
use incular_widgets::{EditableText, Text, Widget};

const MESSAGE: &[u8] = br#"{"type":"fontsChange"}"#;

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800.0, 600.0))
}

fn font_change_relayouts_at_the_frame(make_text: impl Fn() -> Widget) {
    let mut runtime = Runtime::new(make_text()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(
        runtime
            .run_frame(bounds())
            .unwrap()
            .1
            .laid_out_render_objects,
        0
    );
    let element = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    let old = runtime.tree().text_layout(render).unwrap();
    let metrics = old.metrics;
    let prior_lines = old.lines.clone();

    let app = Application::from_runtime(runtime, |_| {});
    let id = app.active_window_ids()[0];
    assert!(!app.handle_system_message("flutter/other", MESSAGE));
    assert!(!app.handle_system_message("flutter/system", br#"{"type":"other"}"#));
    assert!(app.handle_system_message("flutter/system", MESSAGE));
    assert!(app.frame_requested(id));
    let mut runtime = app.into_runtime();
    assert_eq!(runtime.tree().render_needs_layout(render), Some(false));
    assert!(std::sync::Arc::ptr_eq(
        &prior_lines,
        &runtime.tree().text_layout(render).unwrap().lines,
    ));

    let animation_ran = Rc::new(Cell::new(false));
    let callback_flag = animation_ran.clone();
    incular_animation::scheduler::schedule_frame_callback(move |_| callback_flag.set(true));
    assert!(!animation_ran.get());
    let (_, changed) = runtime.run_frame(bounds()).unwrap();
    assert!(animation_ran.get());
    assert_eq!(changed.updated_elements, 0);
    assert_eq!(changed.rebuilt_elements, 0);
    assert_eq!(changed.laid_out_render_objects, 1);
    assert_eq!(changed.repainted_render_objects, 1);
    assert_eq!(runtime.tree().render_id(element), Some(render));
    let updated = runtime.tree().text_layout(render).unwrap();
    assert_eq!(updated.metrics, metrics);
    assert!(!std::sync::Arc::ptr_eq(&prior_lines, &updated.lines));
    assert_eq!(
        runtime
            .run_frame(bounds())
            .unwrap()
            .1
            .laid_out_render_objects,
        0
    );
}

#[test]
fn a_mounted_raw_paragraph_relayouts_on_the_font_notification_frame() {
    font_change_relayouts_at_the_frame(|| {
        Text::new("text widget")
            .text_direction(TextDirection::Ltr)
            .into()
    });
}

#[test]
fn a_mounted_raw_editor_relayouts_on_the_font_notification_frame() {
    font_change_relayouts_at_the_frame(|| {
        EditableText::new(TextEditingController::with_text("text widget"))
            .text_direction(TextDirection::Ltr)
            .into()
    });
}

#[test]
fn a_non_text_tree_does_not_relayout_on_font_change() {
    let mut app = Application::new(|_| Widget::box_(Size::new(30.0, 20.0), Color::BLACK)).unwrap();
    let id = app.active_window_ids()[0];
    let frame = |app: &mut Application| {
        app.run_window_frame_at(id, bounds(), Instant::now())
            .unwrap()
            .unwrap()
            .1
    };
    frame(&mut app);
    assert!(app.handle_system_message("flutter/system", MESSAGE));
    let changed = frame(&mut app);
    assert_eq!(changed.laid_out_render_objects, 0);
    assert_eq!(changed.repainted_render_objects, 0);
}

#[test]
fn a_notice_during_transient_callbacks_waits_for_the_next_frame() {
    let mut runtime =
        incular_runtime::Runtime::new(Text::new("Hello").text_direction(TextDirection::Ltr).into())
            .unwrap();
    runtime.run_frame(bounds()).unwrap();
    let element = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    let old_metrics = runtime.tree().text_layout(render).unwrap().metrics;

    incular_animation::scheduler::schedule_frame_callback(move |_| {
        incular_text::TextEngine::notify_system_fonts_changed();
    });
    let (_, receiving_frame) = runtime.run_frame(bounds()).unwrap();
    assert_eq!(receiving_frame.laid_out_render_objects, 0);
    assert_eq!(
        runtime.tree().text_layout(render).unwrap().metrics,
        old_metrics
    );
    assert!(runtime.frame_requested());

    let (_, deferred_frame) = runtime.run_frame(bounds()).unwrap();
    assert_eq!(deferred_frame.laid_out_render_objects, 1);
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(
        runtime.tree().text_layout(render).unwrap().metrics,
        old_metrics
    );
}

#[test]
fn banner_is_paint_dirty_before_the_next_font_update_frame() {
    use incular_runtime::Runtime;
    use incular_widgets::{Banner, BannerLocation};

    let banner = Banner::new("message", BannerLocation::TopStart)
        .text_direction(TextDirection::Ltr)
        .layout_direction(TextDirection::Ltr)
        .child(Text::new("dependent paragraph").text_direction(TextDirection::Ltr));
    let mut runtime = Runtime::new(banner.into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let banner_element = runtime.tree().root().unwrap();
    let banner_id = runtime.tree().render_id(banner_element).unwrap();
    let paragraph = runtime.tree().children(banner_element).unwrap()[0];
    let paragraph_id = runtime.tree().render_id(paragraph).unwrap();
    let metrics = runtime.tree().text_layout(paragraph_id).unwrap().metrics;
    assert_eq!(runtime.tree().render_needs_paint(banner_id), Some(false));

    let app = Application::from_runtime(runtime, |_| {});
    assert!(app.handle_system_message("flutter/system", MESSAGE));
    let mut runtime = app.into_runtime();
    assert_eq!(runtime.tree().render_needs_paint(banner_id), Some(true));
    assert_eq!(runtime.tree().render_needs_layout(banner_id), Some(false));
    assert_eq!(
        runtime.tree().render_needs_layout(paragraph_id),
        Some(false)
    );
    assert_eq!(runtime.tree().render_needs_paint(paragraph_id), Some(false));
    assert_eq!(
        runtime.tree().text_layout(paragraph_id).unwrap().metrics,
        metrics
    );

    let (_, frame) = runtime.run_frame(bounds()).unwrap();
    assert!(frame.repainted_render_objects > 0);
    assert_eq!(runtime.tree().render_needs_paint(banner_id), Some(false));
    assert_eq!(runtime.tree().render_id(banner_element), Some(banner_id));
}

#[test]
fn an_opted_in_custom_delegate_keeps_text_layout_until_the_font_refresh_frame() {
    use incular_runtime::Runtime;
    use incular_text::{TextAlign, TextEngine, TextLayout, TextStyle};
    use incular_widgets::{
        CustomMultiChildLayout, CustomSingleChildLayout, MultiChildLayoutContext,
        MultiChildLayoutDelegate, SingleChildLayoutDelegate, Stack,
    };
    use std::{cell::RefCell, sync::Arc};

    struct State {
        engine: RefCell<TextEngine>,
        current: RefCell<Option<Arc<TextLayout>>>,
        calls: Cell<usize>,
    }

    struct FontDriven(Rc<State>);
    impl SingleChildLayoutDelegate for FontDriven {
        fn get_size(&self, constraints: Constraints) -> Size {
            self.0.calls.set(self.0.calls.get() + 1);
            let mut engine = self.0.engine.borrow_mut();
            engine.sync_system_fonts();
            let shaped = engine.layout(
                "custom system font layout",
                &TextStyle::default(),
                Some(constraints.max_width()),
                TextAlign::Start,
            );
            let size = shaped.metrics.size;
            *self.0.current.borrow_mut() = Some(shaped);
            constraints.constrain(size)
        }

        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }

    impl MultiChildLayoutDelegate for FontDriven {
        fn get_size(&self, constraints: Constraints) -> Size {
            SingleChildLayoutDelegate::get_size(self, constraints)
        }

        fn perform_layout(&self, _: Size, _: &mut MultiChildLayoutContext<'_>) {}

        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }

    let state = || {
        Rc::new(State {
            engine: RefCell::new(TextEngine::new()),
            current: RefCell::new(None),
            calls: Cell::new(0),
        })
    };
    let subscribed = state();
    let unaffected = state();
    let multi = state();
    let counts = || {
        (
            subscribed.calls.get(),
            unaffected.calls.get(),
            multi.calls.get(),
        )
    };
    let widget = |state: &Rc<State>, key, enabled| {
        Widget::from(
            CustomSingleChildLayout::without_child(FontDriven(state.clone()))
                .relayout_on_system_font_change(enabled),
        )
        .with_key(key)
    };
    let scene = Stack::new([
        widget(&subscribed, "subscribed", true),
        widget(&unaffected, "unaffected", false),
        Widget::from(
            CustomMultiChildLayout::new(FontDriven(multi.clone()), std::iter::empty::<Widget>())
                .relayout_on_system_font_change(true),
        )
        .with_key("multi"),
    ]);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let app = Application::from_runtime(runtime, |_| {});
    let old = subscribed.current.borrow().clone().unwrap();
    let old_multi = multi.current.borrow().clone().unwrap();
    assert!(old.metrics.size.width > 0. && old.metrics.size.height > 0.);
    assert!(!old.lines.is_empty());
    assert_eq!(counts(), (1, 1, 1));

    assert!(app.handle_system_message("flutter/system", MESSAGE));
    let mut runtime = app.into_runtime();
    let element = runtime
        .tree()
        .element_with_key(&"subscribed".into())
        .unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    assert_eq!(runtime.tree().render_needs_layout(render), Some(false));
    assert!(Arc::ptr_eq(
        &old,
        subscribed.current.borrow().as_ref().unwrap()
    ));
    assert_eq!(counts(), (1, 1, 1));

    let (_, refreshed) = runtime.run_frame(bounds()).unwrap();
    assert_eq!(refreshed.updated_elements, 0);
    assert_eq!(refreshed.rebuilt_elements, 0);
    assert_eq!(counts(), (2, 1, 2));
    let new = subscribed.current.borrow().clone().unwrap();
    assert!(!Arc::ptr_eq(&old, &new));
    assert_eq!(new.metrics, old.metrics);
    let new_multi = multi.current.borrow().clone().unwrap();
    assert!(!Arc::ptr_eq(&old_multi, &new_multi));
    assert_eq!(new_multi.metrics, old_multi.metrics);
    assert_eq!(runtime.tree().render_id(element), Some(render));
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(counts(), (2, 1, 2));
}

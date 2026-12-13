use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_controls::widget_previews::preview_soft_restart_button;
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, SizedBox, Text, Widget, widget_previews::restart::PreviewSoftRestart,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 180.)))
        .unwrap();
}

#[test]
fn soft_restart_keeps_the_old_extent_for_one_frame_and_then_remounts_only_that_preview() {
    let restart = PreviewSoftRestart::default();
    let starts = Rc::new(Cell::new(0));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observer = restart.observe({
        let events = events.clone();
        move |value| events.borrow_mut().push(value)
    });
    let original_size = Size::new(120., 42.);
    let preview = restart.wrap({
        let starts = starts.clone();
        move || {
            starts.set(starts.get() + 1);
            Widget::from(SizedBox::from_size(original_size).child(Text::new("Foo")))
                .with_key("preview.restart.content")
        }
    });
    let unrelated = Widget::from(Text::new("Another Preview")).with_key("other.preview");
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Column::new([
                preview_soft_restart_button(restart.clone()),
                preview,
                unrelated,
            ]),
        )
        .into(),
    )
    .unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    let old_preview = runtime
        .tree()
        .element_with_key(&"preview.restart.content".into())
        .unwrap();
    let other = runtime
        .tree()
        .element_with_key(&"other.preview".into())
        .unwrap();
    assert_eq!(starts.get(), 1);
    assert_eq!(restart.last_child_size(), original_size);

    let tree = runtime.tree();
    let button = tree
        .element_with_key(&"preview.restart.soft".into())
        .unwrap();
    let bounds = tree.element_bounds(button).unwrap();
    let position = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { position, phase });
    }
    assert!(restart.is_restarting());
    assert_eq!(*events.borrow(), [true]);
    assert!(!restart.request());
    frame(&mut runtime);

    let tree = runtime.tree();
    let placeholder = tree
        .element_with_key(&"preview.restart.placeholder".into())
        .unwrap();
    assert_eq!(
        tree.element_bounds(placeholder).unwrap().size,
        original_size
    );
    assert!(
        tree.element_with_key(&"preview.restart.content".into())
            .is_none()
    );
    assert!(
        !tree
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("Foo"))
    );
    assert_eq!(tree.element_with_key(&"other.preview".into()), Some(other));
    assert_eq!(*events.borrow(), [true, false]);
    assert_eq!(starts.get(), 1);

    frame(&mut runtime);
    let tree = runtime.tree();
    let new_preview = tree
        .element_with_key(&"preview.restart.content".into())
        .unwrap();
    assert_ne!(new_preview, old_preview);
    assert!(
        tree.element_with_key(&"preview.restart.placeholder".into())
            .is_none()
    );
    assert!(
        tree.semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("Foo"))
    );
    assert_eq!(tree.element_with_key(&"other.preview".into()), Some(other));
    assert_eq!(starts.get(), 2);
}

#[test]
fn the_theme_and_leaf_remount_but_brightness_and_the_neighbor_survive() {
    use incular_config::Brightness::{Dark, Light};
    use incular_controls::widget_previews::PreviewCardControls;
    use incular_core::ValueNotifier;
    use incular_widgets::{
        BuildContext, StateSetter, StatefulBuilder, TransformationController,
        widget_previews::PreviewBuilder,
    };

    let restart = PreviewSoftRestart::default();
    let brightness = ValueNotifier::new(Light);
    let theme_state = Rc::new(RefCell::new(None::<StateSetter>));
    let leaf_state = Rc::new(RefCell::new(None::<StateSetter>));
    let mut preview = PreviewBuilder::new();
    preview.theme = Some(Rc::new({
        let theme_state = theme_state.clone();
        move || {
            let theme_state = theme_state.clone();
            Rc::new(move |_: &BuildContext<'_>, child: Widget| {
                let theme_state = theme_state.clone();
                Widget::from(StatefulBuilder::new(move |context, state| {
                    *theme_state.borrow_mut() = Some(state);
                    let name = match context.media_query_platform_brightness().unwrap() {
                        Light => "Light theme",
                        Dark => "Dark theme",
                    };
                    Column::new([Widget::from(Text::new(name)), child.clone()]).into()
                }))
                .with_key("restart.theme")
            })
        }
    }));
    let content = preview.build().compose_with_restart(
        {
            let leaf_state = leaf_state.clone();
            move || {
                let leaf_state = leaf_state.clone();
                Widget::from(StatefulBuilder::new(move |_, state| {
                    *leaf_state.borrow_mut() = Some(state);
                    Text::new("Preview leaf").into()
                }))
                .with_key("restart.leaf")
            }
        },
        brightness.clone(),
        &restart,
    );
    let controls = PreviewCardControls::new(
        TransformationController::new(),
        brightness.clone(),
        restart.clone(),
    );
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Column::new([
                controls.into(),
                content,
                Widget::from(Text::new("Neighbor")).with_key("restart.neighbor"),
            ]),
        )
        .into(),
    )
    .unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    let id = |rt: &Runtime, key: &str| rt.tree().element_with_key(&key.into());
    let tap = |rt: &mut Runtime, key| {
        let rect = rt.tree().element_bounds(id(rt, key).unwrap()).unwrap();
        let position = rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = rt.handle_input(InputEvent::Pointer { position, phase });
        }
        frame(rt);
    };
    let visible = |rt: &Runtime, text| {
        rt.tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(text))
    };
    let theme = id(&runtime, "restart.theme").unwrap();
    let leaf = id(&runtime, "restart.leaf").unwrap();
    let neighbor = id(&runtime, "restart.neighbor").unwrap();
    let old_theme_state = theme_state.borrow().clone().unwrap();
    let old_leaf_state = leaf_state.borrow().clone().unwrap();
    tap(&mut runtime, "preview.brightness.toggle");
    assert_eq!(brightness.value(), Dark);
    assert!(visible(&runtime, "Dark theme"));
    assert_eq!(id(&runtime, "restart.theme"), Some(theme));
    assert_eq!(id(&runtime, "restart.leaf"), Some(leaf));
    let size = restart.last_child_size();
    assert!(size.width > 0. && size.height > 0.);

    tap(&mut runtime, "preview.restart.soft");
    let placeholder = id(&runtime, "preview.restart.placeholder").unwrap();
    assert_eq!(
        runtime.tree().element_bounds(placeholder).unwrap().size,
        size
    );
    assert_eq!(id(&runtime, "restart.theme"), None);
    assert_eq!(id(&runtime, "restart.leaf"), None);
    assert!(!old_theme_state.is_mounted() && !old_leaf_state.is_mounted());
    assert!(!visible(&runtime, "Dark theme"));
    assert_eq!(brightness.value(), Dark);
    assert_eq!(id(&runtime, "restart.neighbor"), Some(neighbor));

    frame(&mut runtime);
    assert!(id(&runtime, "preview.restart.placeholder").is_none());
    assert_ne!(id(&runtime, "restart.theme").unwrap(), theme);
    assert_ne!(id(&runtime, "restart.leaf").unwrap(), leaf);
    assert!(theme_state.borrow().as_ref().unwrap().is_mounted());
    assert!(leaf_state.borrow().as_ref().unwrap().is_mounted());
    assert!(visible(&runtime, "Dark theme"));
    assert_eq!(brightness.value(), Dark);
    assert_eq!(id(&runtime, "restart.neighbor"), Some(neighbor));
}

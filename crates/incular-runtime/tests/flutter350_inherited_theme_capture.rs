use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    Builder, DefaultTextStyle, Directionality, GestureDetector, HitTestBehavior, Icon, IconData,
    IconTheme, IconThemeData, InheritedTheme, RawPointerEvent, Row, Text, Widget, WidgetsApp,
    WidgetsAppController,
    internal::{ElementId, RenderKind, WidgetTree},
};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn visible(tree: &WidgetTree, label: &str) -> bool {
    tree.semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(label))
}

fn text_style(tree: &WidgetTree, id: ElementId) -> Option<&TextStyle> {
    if let Some(RenderKind::Text { style, .. }) = tree
        .render_id(id)
        .and_then(|id| tree.render_object_kind(id))
    {
        return Some(style);
    }
    tree.children(id)?
        .iter()
        .find_map(|child| text_style(tree, *child))
}

fn appearance(tree: &WidgetTree, key: &str) -> (Option<f32>, Option<Color>) {
    let id = tree.element_with_key(&key.into()).unwrap();
    let style = text_style(tree, id).unwrap();
    (
        style.has_explicit_size.then_some(style.size),
        style.has_explicit_color.then_some(style.color),
    )
}

fn icon(key: &str) -> Widget {
    Widget::from(Icon::from_data(IconData::new(u32::from('A')))).with_key(key)
}

fn pair(label: &'static str, icon_name: &str) -> Widget {
    Row::new([
        icon(icon_name),
        Widget::from(Text::new(label)).with_key(label),
    ])
    .into()
}

fn tap(runtime: &mut Runtime, key: &str) {
    let tree = runtime.tree();
    let bounds = tree
        .element_bounds(tree.element_with_key(&key.into()).unwrap())
        .unwrap();
    let center = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    let now = Instant::now();
    for (phase, buttons, delay) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON, 0),
        (PointerPhase::Up, 0, 16),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            2,
            PointerDeviceKind::Touch,
            buttons,
            center,
            phase,
            now + Duration::from_millis(delay),
        ));
    }
    frame(runtime);
}

/// inherited_theme_test.dart:31
#[test]
fn a_pushed_route_only_reuses_the_closest_themes_when_they_are_captured() {
    let capture = Rc::new(Cell::new(false));
    let navigator = Rc::new(RefCell::new(None::<WidgetsAppController>));
    let next_child = Rc::new(RefCell::new(None::<Widget>));
    let home = Builder::new({
        let capture = capture.clone();
        let navigator = navigator.clone();
        let next_child = next_child.clone();
        move |context| {
            let themes = InheritedTheme::capture(context);
            let capture = capture.clone();
            let navigator = navigator.clone();
            let next_child = next_child.clone();
            GestureDetector::new(pair("Tap", "tap icon"))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || {
                    let child = pair("Hello", "hello icon");
                    *next_child.borrow_mut() = Some(if capture.get() {
                        themes.wrap(child)
                    } else {
                        child
                    });
                    navigator
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .push_route("/hello")
                        .unwrap();
                })
                .into()
        }
    });
    let app = WidgetsApp::new(DefaultTextStyle::new(
        TextStyle::new().font_size(48.).color(BLUE),
        IconTheme::from_data(
            IconThemeData::new().size(32.).color(GREEN),
            DefaultTextStyle::new(
                TextStyle::new().font_size(32.).color(GREEN),
                IconTheme::from_data(IconThemeData::new().size(48.).color(BLUE), home),
            ),
        ),
    ))
    .route("/hello", move || next_child.borrow_mut().take().unwrap())
    .checked_mode_banner(false);
    let controller = app.controller();
    *navigator.borrow_mut() = Some(controller.clone());
    let mut runtime = Runtime::new(app.into()).unwrap();
    frame(&mut runtime);
    let text = (Some(32.), Some(GREEN));
    let icon = (Some(48.), Some(BLUE));
    let verify_home = |tree: &WidgetTree| {
        assert!(visible(tree, "Tap"));
        assert!(!visible(tree, "Hello"));
        assert_eq!(appearance(tree, "Tap"), text);
        assert_eq!(appearance(tree, "tap icon"), icon);
    };
    verify_home(runtime.tree());
    tap(&mut runtime, "Tap");
    assert!(!visible(runtime.tree(), "Tap"));
    assert!(visible(runtime.tree(), "Hello"));
    for (name, displaced) in [("Hello", text), ("hello icon", icon)] {
        let actual = appearance(runtime.tree(), name);
        assert_ne!(actual.0, displaced.0, "{name}'s font size");
        assert_ne!(actual.1, displaced.1, "{name}'s color");
    }

    capture.set(true);
    assert!(controller.dispatch_back());
    frame(&mut runtime);
    verify_home(runtime.tree());
    tap(&mut runtime, "Tap");
    assert!(!visible(runtime.tree(), "Tap"));
    assert!(visible(runtime.tree(), "Hello"));
    assert_eq!(appearance(runtime.tree(), "Hello"), text);
    assert_eq!(appearance(runtime.tree(), "hello icon"), icon);
}

/// inherited_theme_test.dart:147
#[test]
fn capturing_a_second_icon_does_not_restore_the_outer_icon_theme() {
    let second = Builder::new(|context| InheritedTheme::capture_all(context, icon("two")));
    let child = Row::new([icon("one"), second.into()]);
    let root = IconTheme::from_data(
        IconThemeData::new().color(BLUE),
        IconTheme::from_data(IconThemeData::new().size(48.).color(GREEN), child),
    );
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap();
    frame(&mut runtime);
    for key in ["one", "two"] {
        assert_eq!(appearance(runtime.tree(), key), (Some(48.), Some(GREEN)));
    }
}

/// inherited_theme_test.dart:207
#[test]
fn a_captured_nearest_text_style_keeps_its_font_size_unset() {
    let world = Builder::new(|context| {
        InheritedTheme::capture_all(context, Widget::from(Text::new("World")).with_key("world"))
    });
    let row = Row::new([
        Widget::from(Text::new("Hello")).with_key("hello"),
        world.into(),
    ]);
    let root = DefaultTextStyle::new(
        TextStyle::new().font_size(48.),
        DefaultTextStyle::new(TextStyle::new().color(GREEN), row),
    );
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap();
    frame(&mut runtime);
    for key in ["hello", "world"] {
        assert_eq!(appearance(runtime.tree(), key), (None, Some(GREEN)));
    }
}

#[test]
fn capture_freezes_the_closest_custom_theme_and_ignores_unmarked_state() {
    use incular_widgets::CapturedThemes;

    #[derive(Clone)]
    struct ProbeTheme(u32);

    #[derive(Clone)]
    struct Unmarked;

    let snapshot = Rc::new(RefCell::new(None::<CapturedThemes>));
    let source = |value| {
        let leaf = Builder::new({
            let snapshot = snapshot.clone();
            move |context| {
                snapshot
                    .borrow_mut()
                    .get_or_insert_with(|| InheritedTheme::capture(context));
                let live = context.depend_on::<ProbeTheme>().unwrap().0;
                Text::new(format!("source {live}")).into()
            }
        });
        Directionality::new(
            TextDirection::Ltr,
            InheritedTheme::scope(
                ProbeTheme(1),
                Widget::environment_scope(Unmarked, InheritedTheme::scope(ProbeTheme(value), leaf)),
            ),
        )
        .into()
    };

    let mut runtime = Runtime::new(source(2)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    assert!(visible(runtime.tree(), "source 2"));
    runtime.schedule_update(root, source(3)).unwrap();
    frame(&mut runtime);
    assert!(visible(runtime.tree(), "source 3"));

    let captured = snapshot.borrow_mut().take().unwrap();
    assert_eq!(captured.len(), 1);
    let target = captured.wrap(Builder::new(|context| {
        assert!(context.find::<Unmarked>().is_none());
        InheritedTheme::capture_all(
            context,
            Builder::new(|target| {
                let captured = target.depend_on::<ProbeTheme>().unwrap().0;
                Text::new(format!("captured {captured}")).into()
            }),
        )
    }));
    runtime
        .schedule_update(root, Directionality::new(TextDirection::Ltr, target).into())
        .unwrap();
    frame(&mut runtime);
    assert!(visible(runtime.tree(), "captured 2"));
}

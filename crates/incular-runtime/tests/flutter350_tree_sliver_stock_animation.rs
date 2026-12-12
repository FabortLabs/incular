//! Stock TreeSliver disclosure: retained label positions during collapse.

use std::time::{Duration, Instant};

use incular_animation::{AnimationStyle, Curves};
use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, DefaultTextStyle, Directionality, RawPointerEvent, Sliver, TextDirection,
    TextStyle, TreeSliver, TreeSliverNode, Widget,
    internal::{ElementId, RenderKind, WidgetTree},
};

fn find_label(tree: &WidgetTree, element: ElementId, label: &str) -> Option<ElementId> {
    if tree
        .render_id(element)
        .and_then(|id| tree.render_object_kind(id))
        .is_some_and(|kind| matches!(kind, RenderKind::Text { text, .. } if text == label))
    {
        return Some(element);
    }
    tree.children(element)?
        .iter()
        .find_map(|&child| find_label(tree, child, label))
}

fn tap_disclosure(runtime: &mut Runtime, y: f32, now: Instant) {
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                91,
                PointerDeviceKind::Mouse,
                buttons,
                Offset::new(23., y),
                phase,
                now,
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
    }
}

fn scene(sliver: TreeSliver<&'static str>, style: &TextStyle) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        DefaultTextStyle::new(
            style.clone(),
            CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).clip_behavior(Clip::None),
        ),
    )
    .into()
}

fn pinned_style() -> Option<TextStyle> {
    const FAMILY: &str = "Pinned TreeSliver stock animation Ahem";
    let path = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("Pinned Flutter Ahem unavailable; stock-row comparison not run.");
        return None;
    };
    incular_text::register_application_font_as(FAMILY, bytes);
    Some(
        TextStyle::new()
            .font_family(FAMILY)
            .font_size(48.)
            .font_weight(incular_text::FontWeight::W900)
            .color(Color::BLACK)
            .decoration(incular_text::TextDecoration::UNDERLINE)
            .decoration_style(incular_text::TextDecorationStyle::Double)
            .decoration_color(Color::rgba(255, 255, 0, 255)),
    )
}

fn stock_model(second_expanded: bool) -> TreeSliver<&'static str> {
    let node = TreeSliverNode::new;
    TreeSliver::from_nodes(vec![
        node("First"),
        node("Second")
            .with_children([
                node("alpha").with_children([node("uno"), node("dos"), node("tres")]),
                node("beta"),
                node("kappa"),
            ])
            .expanded(second_expanded),
        node("Third")
            .with_children([node("gamma"), node("delta"), node("epsilon")])
            .expanded(true),
        node("Fourth"),
    ])
}

#[test]
fn stock_disclosure_bounce_collapse_and_no_animation_use_the_retained_branch() {
    let Some(style) = pinned_style() else {
        return;
    };
    let model = stock_model(true);
    let controller = model.controller();
    let second = controller.get_node_for(&"Second").unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(model.clone(), &style)).unwrap();
    let t = Instant::now();
    runtime.run_frame_at(host, t).unwrap();
    let root = runtime.tree().root().unwrap();
    let lookup = |runtime: &Runtime, label: &str| find_label(runtime.tree(), root, label);
    let ys = |runtime: &Runtime| {
        ["alpha", "beta", "kappa"].map(|label| {
            let node = lookup(runtime, label).unwrap_or_else(|| panic!("missing {label}"));
            runtime
                .tree()
                .element_bounds(node)
                .unwrap()
                .origin
                .y
                .floor()
        })
    };
    let alpha = lookup(&runtime, "alpha").unwrap();
    assert_eq!(ys(&runtime), [88., 128., 168.]);

    runtime
        .schedule_update(
            root,
            scene(
                model.clone().toggle_animation_style(
                    AnimationStyle::new()
                        .curve(Curves::BOUNCE_IN)
                        .duration(Duration::from_millis(500)),
                ),
                &style,
            ),
        )
        .unwrap();
    let preset = t + Duration::from_millis(16);
    runtime.run_frame_at(host, preset).unwrap();
    assert_eq!(lookup(&runtime, "alpha"), Some(alpha));
    tap_disclosure(&mut runtime, 60., preset + Duration::from_millis(2));
    assert!(!controller.is_expanded(second));
    let start = preset + Duration::from_millis(20);
    runtime.run_frame_at(host, start).unwrap();
    assert_eq!(ys(&runtime), [88., 128., 168.]);

    for (ms, expected) in [(200, [-22., 18., 58.]), (400, [-25., 15., 55.])] {
        runtime
            .run_frame_at(host, start + Duration::from_millis(ms))
            .unwrap();
        assert_eq!(ys(&runtime), expected, "{ms} ms");
    }
    runtime
        .run_frame_at(host, start + Duration::from_millis(520))
        .unwrap();
    assert!(lookup(&runtime, "alpha").is_none());

    runtime
        .schedule_update(
            root,
            scene(
                model.toggle_animation_style(AnimationStyle::NO_ANIMATION),
                &style,
            ),
        )
        .unwrap();
    let disabled = start + Duration::from_millis(550);
    runtime.run_frame_at(host, disabled).unwrap();
    assert!(lookup(&runtime, "alpha").is_none());
    tap_disclosure(&mut runtime, 60., disabled + Duration::from_millis(2));
    let (paint, _) = runtime
        .run_frame_at(host, disabled + Duration::from_millis(16))
        .unwrap();
    assert_eq!(ys(&runtime), [88., 128., 168.]);
    assert!(
        !paint.expanded().commands().iter().any(|op| {
            matches!(op, incular_rendering::PaintCommand::PushClip { rect }
                if rect.origin == Offset::new(0., 80.) && rect.size.width == 800.)
        }),
        "no animation means no temporary segment clip"
    );
}

#[test]
fn opposite_stock_disclosures_keep_outgoing_rows_stationary_until_removal() {
    use incular_core::Rect;
    use incular_rendering::PaintCommand;

    let Some(style) = pinned_style() else {
        return;
    };
    let model = stock_model(false);
    let controller = model.controller();
    let second = controller.get_node_for(&"Second").unwrap();
    let third = controller.get_node_for(&"Third").unwrap();
    let mut runtime = Runtime::new(scene(model, &style)).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let t = Instant::now();
    runtime.run_frame_at(host, t).unwrap();
    let root = runtime.tree().root().unwrap();
    let bounds = |runtime: &Runtime, label: &str| {
        let tree = runtime.tree();
        tree.element_bounds(find_label(tree, root, label)?)
    };
    let rect = |x, y, width| Rect::from_origin_size(Offset::new(x, y), Size::new(width, 24.));
    assert_eq!(bounds(&runtime, "Second"), Some(rect(46., 48., 288.)));
    assert_eq!(bounds(&runtime, "Third"), Some(rect(46., 88., 240.)));
    assert_eq!(bounds(&runtime, "gamma"), Some(rect(56., 128., 240.)));
    assert!(bounds(&runtime, "alpha").is_none());

    tap_disclosure(&mut runtime, 100., t + Duration::from_millis(3));
    tap_disclosure(&mut runtime, 60., t + Duration::from_millis(6));
    assert!(!controller.is_expanded(third));
    assert!(controller.is_expanded(second));

    let start = t + Duration::from_millis(15);
    let (first_paint, _) = runtime.run_frame_at(host, start).unwrap();
    let initial_runs: Vec<_> = first_paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
            _ => None,
        })
        .collect();
    // Flutter's recording test lists beta and kappa under a clip that
    // excludes them both. Native can emit neither draw and still retain
    // their row positions.
    assert_eq!(initial_runs, [5, 1, 6, 1, 5, 5, 5, 7, 6]);
    assert_eq!(bounds(&runtime, "Second"), Some(rect(46., 48., 288.)));
    assert_eq!(bounds(&runtime, "Third"), Some(rect(46., 88., 240.)));
    assert_eq!(bounds(&runtime, "gamma"), Some(rect(56., 128., 240.)));
    assert_eq!(bounds(&runtime, "beta"), Some(rect(56., 8., 192.)));
    assert_eq!(bounds(&runtime, "alpha"), Some(rect(56., -32., 240.)));
    for (ms, third_y, alpha_y) in [(15, 100., -20.), (30, 112., -8.)] {
        runtime
            .run_frame_at(host, start + Duration::from_millis(ms))
            .unwrap();
        assert_eq!(bounds(&runtime, "Second"), Some(rect(46., 48., 288.)));
        assert_eq!(bounds(&runtime, "Third").unwrap().origin.y.floor(), third_y);
        assert_eq!(bounds(&runtime, "alpha").unwrap().origin.y.floor(), alpha_y);
        assert_eq!(bounds(&runtime, "gamma"), Some(rect(56., 128., 240.)));
    }

    let (paint, _) = runtime
        .run_frame_at(host, start + Duration::from_millis(160))
        .unwrap();
    assert_eq!(bounds(&runtime, "Second"), Some(rect(46., 48., 288.)));
    assert_eq!(bounds(&runtime, "Third"), Some(rect(46., 208., 240.)));
    assert_eq!(bounds(&runtime, "alpha"), Some(rect(56., 88., 240.)));
    assert!(bounds(&runtime, "gamma").is_none());
    let run_sizes = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(run_sizes, [5, 1, 6, 1, 5, 4, 5, 1, 5, 6]);
}

#[test]
fn stock_disclosure_expansion_positions_cached_rows_before_they_become_visible() {
    use incular_core::Rect;
    use incular_rendering::PaintCommand;

    let Some(style) = pinned_style() else {
        return;
    };
    let mut runtime = Runtime::new(scene(stock_model(false), &style)).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let t = Instant::now();
    runtime.run_frame_at(host, t).unwrap();
    let root = runtime.tree().root().unwrap();
    let bounds = |runtime: &Runtime, label: &str| {
        let tree = runtime.tree();
        tree.element_bounds(find_label(tree, root, label)?)
    };
    let rect = |x, y, width| Rect::from_origin_size(Offset::new(x, y), Size::new(width, 24.));
    assert!(bounds(&runtime, "alpha").is_none());
    tap_disclosure(&mut runtime, 60., t + Duration::from_millis(2));

    let start = t + Duration::from_millis(15);
    let (first, _) = runtime.run_frame_at(host, start).unwrap();
    assert_eq!(bounds(&runtime, "alpha"), Some(rect(56., -32., 240.)));
    assert_eq!(bounds(&runtime, "beta"), Some(rect(56., 8., 192.)));
    assert_eq!(bounds(&runtime, "kappa"), Some(rect(56., 48., 240.)));
    assert!(
        !first
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::GlyphRun { run, .. } if run.glyphs.len() == 4))
    );

    runtime
        .run_frame_at(host, start + Duration::from_millis(50))
        .unwrap();
    for (label, y, width) in [
        ("alpha", 8., 240.),
        ("beta", 48., 192.),
        ("kappa", 88., 240.),
    ] {
        let native = bounds(&runtime, label).unwrap();
        assert_eq!(native.origin.y.floor(), y, "{label}");
        assert_eq!(native.origin.x, 56.);
        assert_eq!(native.size, Size::new(width, 24.));
    }
    runtime
        .run_frame_at(host, start + Duration::from_millis(160))
        .unwrap();
    assert_eq!(bounds(&runtime, "alpha"), Some(rect(56., 88., 240.)));
    assert_eq!(bounds(&runtime, "beta"), Some(rect(56., 128., 192.)));
    assert_eq!(bounds(&runtime, "kappa"), Some(rect(56., 168., 240.)));
}

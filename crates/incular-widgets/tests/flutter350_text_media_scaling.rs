use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_text::{LineHeight, TextEngine, TextScaler, TextScalerKind, TextStyle};
use incular_widgets::{
    Builder, Center, MediaQuery, Text, Widget,
    internal::{Key, RenderKind, TreeError, WidgetTree},
};

const FAMILY: &str = "Pinned Flutter text scaling";

fn pinned_tree() -> Option<WidgetTree> {
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FAMILY, std::fs::read(font).unwrap()));
    Some(WidgetTree::with_text_engine(engine))
}

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn text(font_size: Option<f32>) -> Text {
    let mut style = TextStyle::default().font_family(FAMILY);
    if let Some(size) = font_size {
        style = style.font_size(size);
    }
    Text::new("Hello")
        .style(style)
        .text_direction(TextDirection::Ltr)
}

fn observe(
    root: &mut WidgetTree,
    key: &Key,
    style: Option<f32>,
    legacy: f32,
    before: Size,
    after: Size,
) {
    let scaler = Rc::new(Cell::new(TextScaler::NO_SCALING));
    let frame = |text| -> Widget {
        let read = scaler.clone();
        let text = Widget::from(text).with_key(key.clone());
        Builder::new(move |context| {
            read.set(MediaQuery::text_scaler_of(context));
            Center::new(text.clone()).into()
        })
        .into()
    };
    let mounted = root.mount(frame(text(style))).unwrap();
    root.layout(viewport()).unwrap();
    let leaf = root.element_with_key(key).unwrap();
    assert_eq!(root.element_layout_size(leaf), Some(before));
    assert_eq!(scaler.get().kind(), TextScalerKind::System);
    assert_eq!(scaler.get().factor(), 1.);
    root.update(mounted, frame(text(style).text_scale_factor(legacy)))
        .unwrap();
    root.layout(viewport()).unwrap();
    assert_eq!(root.element_with_key(key), Some(leaf));
    assert_eq!(root.element_layout_size(leaf), Some(after));
    let painted = root.paint();
    let run = painted
        .commands()
        .iter()
        .find_map(|op| {
            if let PaintCommand::GlyphRun { run, .. } = op {
                Some(run)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(run.font_size, after.height);
}

#[test]
fn default_font_size_obeys_the_legacy_text_scale_factor() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    observe(
        &mut tree,
        &Key::from("Hello"),
        None,
        1.5,
        Size::new(70., 14.),
        Size::new(105., 21.),
    );
}

#[test]
fn explicit_font_size_obeys_the_legacy_text_scale_factor() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    observe(
        &mut tree,
        &Key::from("Hello"),
        Some(20.),
        1.3,
        Size::new(100., 20.),
        Size::new(130., 26.),
    );
}

#[test]
fn clamped_media_query_scaler_reaches_text_without_leaking() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    let key = Key::from("Hello");
    let current = Rc::new(Cell::new(TextScaler::NO_SCALING));
    let render = |text| -> Widget {
        let captured = current.clone();
        let child = Widget::from(text).with_key(key.clone());
        Builder::new(move |context| {
            captured.set(MediaQuery::text_scaler_of(context));
            Center::new(child.clone()).into()
        })
        .into()
    };
    let wrapped = MediaQuery::with_clamped_text_scaling(1.3, 1.3, render(text(None)));
    tree.mount(wrapped).unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(current.get(), TextScaler::linear(1.3));
    let leaf = tree.element_with_key(&key).unwrap();
    let Some(RenderKind::Text { style, .. }) =
        tree.render_object_kind(tree.render_id(leaf).unwrap())
    else {
        panic!("Text did not retain a paragraph");
    };
    assert!((style.size - 18.2).abs() < 0.0001);
    tree.mount(render(text(None))).unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(current.get().kind(), TextScalerKind::System);
    assert_eq!(current.get().factor(), 1.);
    let leaf = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_layout_size(leaf), Some(Size::new(70., 14.)));
}

#[test]
fn scoped_scaler_changes_over_time_but_explicit_scaler_wins_legacy_and_ambient() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    let outer = Key::from("ambient scaler");
    let inner = Key::from("explicit scaler");
    let root = MediaQuery::with_clamped_text_scaling(
        1.25,
        2.,
        incular_widgets::Column::new([
            Widget::from(text(Some(20.))).with_key(outer.clone()),
            Widget::from(
                text(Some(20.))
                    .text_scaler(TextScaler::linear(1.5))
                    .text_scale_factor(3.),
            )
            .with_key(inner.clone()),
        ]),
    );
    tree.mount(root).unwrap();
    for (platform, expected) in [(1., 25.), (1.8, 36.), (3., 40.)] {
        tree.set_environment(RuntimeEnvironment {
            text_scale: platform,
            ..Default::default()
        });
        tree.layout(viewport()).unwrap();
        for (key, size) in [(&outer, expected), (&inner, 30.)] {
            let leaf = tree.element_with_key(key).unwrap();
            assert_eq!(
                tree.element_layout_size(leaf),
                Some(Size::new(size * 5., size))
            );
        }
    }
}

#[test]
fn missing_directionality_reports_the_original_widget_kind() {
    let mut tree = WidgetTree::new();
    let error = tree.mount(Text::new("Hello").into()).unwrap_err();
    assert!(matches!(
        error,
        TreeError::MissingDirectionality { widget: "Text", .. }
    ));
    let diagnostic = error.to_string();
    assert!(diagnostic.contains("Directionality") && diagnostic.contains("Text"));
}

#[test]
fn mounted_plain_text_spacing_overrides_are_not_sticky() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    let key = Key::from("Hello");
    let child = Center::new(Widget::from(text(None)).with_key(key.clone()));
    let data = RuntimeEnvironment {
        line_height_scale_factor_override: Some(2.),
        letter_spacing_override: Some(2.),
        word_spacing_override: Some(2.),
        ..Default::default()
    };
    tree.mount(MediaQuery::new(data, child.clone()).into())
        .unwrap();
    tree.layout(viewport()).unwrap();
    let read = |tree: &WidgetTree| -> (Option<LineHeight>, Option<f32>, Option<f32>) {
        let leaf = tree.element_with_key(&key).unwrap();
        let Some(RenderKind::Text { style, .. }) =
            tree.render_object_kind(tree.render_id(leaf).unwrap())
        else {
            panic!("expected Text");
        };
        (
            style.line_height,
            style
                .has_explicit_letter_spacing
                .then_some(style.letter_spacing),
            style.word_spacing,
        )
    };
    assert_eq!(
        read(&tree),
        (Some(LineHeight::Multiplier(2.)), Some(2.), Some(2.))
    );
    tree.mount(child.into()).unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(read(&tree), (None, None, None));
}

#[test]
fn media_query_from_view_preserves_scaler_provenance_and_updates() {
    use incular_widgets::{SizedBox, ViewController, ViewMetrics};
    let view = ViewController::primary(ViewMetrics::new(640, 480, 1.));
    let observed = Rc::new(Cell::new(TextScaler::NO_SCALING));
    let seen = observed.clone();
    let child = Builder::new(move |context| {
        seen.set(MediaQuery::text_scaler_of(context));
        assert_eq!(context.media_query_size(), Some(Size::new(640., 480.)));
        SizedBox::shrink().into()
    });
    let mut tree = WidgetTree::new();
    tree.mount(MediaQuery::from_view(view.clone(), child.clone()))
        .unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(observed.get().kind(), TextScalerKind::System);
    assert_eq!(observed.get().factor(), 1.);
    assert!(view.set_environment(RuntimeEnvironment {
        text_scale: 1.75,
        ..Default::default()
    }));
    tree.layout(viewport()).unwrap();
    assert_eq!(observed.get().kind(), TextScalerKind::System);
    assert_eq!(observed.get().factor(), 1.75);

    // The selected view still supplies geometry, but not the scaler where
    // a parent MediaQuery explicitly supplied its own policy.
    tree.mount(
        MediaQuery::new(
            RuntimeEnvironment {
                text_scale: 1.25,
                ..Default::default()
            },
            MediaQuery::from_view(view, child),
        )
        .into(),
    )
    .unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(observed.get().kind(), TextScalerKind::Linear);
    assert_eq!(observed.get().factor(), 1.25);
}

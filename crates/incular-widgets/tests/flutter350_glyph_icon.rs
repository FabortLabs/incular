use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_text::{FontWeight, IconData, LineHeight, TextLeadingDistribution, TextStyle};
use incular_widgets::internal::{ElementId, RenderKind, WidgetTree};
use incular_widgets::{
    Center, Directionality, GlyphIcon, Icon, IconTheme, MediaQuery, SizedBox, TextDirection, Widget,
};
use std::hash::{DefaultHasher, Hash, Hasher};

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Center::new(child)).into()
}

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mount(child: impl Into<Widget>) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(child)).expect("mount");
    tree.layout(Constraints::tight(WINDOW)).expect("layout");
    (tree, root)
}

fn glyph(tree: &WidgetTree, id: ElementId) -> Option<(ElementId, &TextStyle)> {
    if let Some(render) = tree.render_id(id)
        && let Some(RenderKind::Text { style, .. }) = tree.render_object_kind(render)
    {
        return Some((id, style));
    }
    tree.children(id)?
        .iter()
        .find_map(|&child| glyph(tree, child))
}

#[test]
fn font_properties_are_used_by_the_rendered_glyph() {
    let (tree, root) = mount(
        Icon::from_data(
            IconData::new(0x41)
                .font_family("Roboto")
                .font_family_fallback(["FallbackFont"]),
        )
        .font_weight(FontWeight::BOLD),
    );
    let (_, style) = glyph(&tree, root).expect("rendered glyph");
    assert_eq!(style.family.name(), "Roboto");
    assert_eq!(style.fallback_families.len(), 1);
    assert_eq!(style.fallback_families[0].name(), "FallbackFont");
    assert_eq!(style.weight, FontWeight::BOLD);
    assert_eq!(style.line_height, Some(LineHeight::Multiplier(1.)));
    assert_eq!(
        style.leading_distribution,
        Some(TextLeadingDistribution::Even)
    );
    assert!(!style.inherit);
}

#[test]
fn package_qualifies_both_primary_and_ordered_fallback_font_names() {
    let (tree, root) = mount(GlyphIcon::new(
        IconData::new(0x41)
            .font_family("Primary")
            .font_family_fallback(["First", "Second"])
            .font_package("icons"),
    ));
    let (_, style) = glyph(&tree, root).expect("rendered glyph");
    assert_eq!(style.family.name(), "packages/icons/Primary");
    assert_eq!(
        style
            .fallback_families
            .iter()
            .map(|f| f.name())
            .collect::<Vec<_>>(),
        ["packages/icons/First", "packages/icons/Second"],
    );
}

#[test]
fn labelled_icons_expose_the_requested_label_even_with_no_glyph() {
    for icon in [None, Some(IconData::new(0x41))] {
        let has_data = icon.is_some();
        let (mut tree, root) = mount(Icon::from_data(icon).semantic_label("a label"));
        assert_eq!(glyph(&tree, root).is_some(), has_data);
        tree.update_semantics();
        let labels = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["a label"], "has glyph: {has_data}");
    }
}

#[test]
fn adding_an_accessibility_label_keeps_the_glyph_element_and_render_object() {
    let icon = GlyphIcon::new(IconData::new(0x41));
    let (mut tree, root) = mount(icon.clone());
    let before = glyph(&tree, root).expect("original glyph").0;
    let render = tree.render_id(before).expect("original render object");
    tree.update(root, scene(icon.semantic_label("a label")))
        .expect("update");
    tree.layout(Constraints::tight(WINDOW)).expect("layout");
    let after = glyph(&tree, root).expect("updated glyph").0;
    assert_eq!(before, after);
    assert_eq!(tree.render_id(after), Some(render));
}

#[test]
fn icon_metadata_compares_hashes_and_formats_by_value() {
    fn hash(data: &IconData) -> u64 {
        let mut state = DefaultHasher::new();
        data.hash(&mut state);
        state.finish()
    }
    let base = IconData::new(123);
    assert_eq!(base, IconData::new(123));
    assert_eq!(hash(&base), hash(&IconData::new(123)));
    for changed in [
        base.clone().match_text_direction(true),
        base.clone().font_family("f"),
        base.clone().font_package("p"),
        base.clone().font_family_fallback(["f"]),
    ] {
        assert_ne!(base, changed);
        assert_ne!(hash(&base), hash(&changed));
    }
    assert_eq!(base.to_string(), "IconData(U+0007B)");
}

#[test]
fn glyphs_respect_zero_area_constraints_and_theme_opacity() {
    let icon = Widget::from(GlyphIcon::new(IconData::new(0x41))).with_key("zero");
    let (mut tree, _) = mount(SizedBox::shrink().child(icon));
    let icon = tree.element_with_key(&"zero".into()).expect("icon");
    assert_eq!(
        tree.element_bounds(icon).expect("laid out").size,
        Size::ZERO
    );
    let _ = tree.paint();

    let (mut tree, root) = mount(
        IconTheme::new(GlyphIcon::new(IconData::new(0x41)).color(Color::WHITE))
            .color(Color::BLACK)
            .opacity(0.5),
    );
    assert_eq!(
        glyph(&tree, root).expect("glyph").1.color,
        Color::rgba(255, 255, 255, 128)
    );
    assert_eq!(
        painted_glyph(&mut tree),
        (24., Color::rgba(255, 255, 255, 128))
    );
}

fn painted_glyph(tree: &mut WidgetTree) -> (f32, Color) {
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::GlyphRun { run, color } => Some((run.font_size, *color)),
            _ => None,
        })
        .expect("symbol painted by glyph pipeline")
}

#[test]
fn inherited_scaling_changes_the_box_and_painted_font_size_exactly_once() {
    let icon = GlyphIcon::new(IconData::new(0x41)).apply_text_scaling(true);
    let (mut tree, _) = mount(MediaQuery::new(
        RuntimeEnvironment {
            text_scale: 2.,
            ..Default::default()
        },
        Widget::from(icon).with_key("scaled icon"),
    ));
    let icon = tree.element_with_key(&"scaled icon".into()).expect("icon");
    assert_eq!(
        tree.element_bounds(icon).expect("box").size,
        Size::new(48., 48.)
    );
    assert_eq!(painted_glyph(&mut tree), (48., Color::BLACK));
}

#[test]
fn glyph_axes_receive_flutter_defaults_and_component_overrides() {
    let styled = |child: Widget| {
        let (tree, root) = mount(child);
        glyph(&tree, root)
            .expect("glyph")
            .1
            .font_variations
            .clone()
            .unwrap()
    };
    let icon = GlyphIcon::new(IconData::new(0x41));
    assert_eq!(
        &*styled(icon.clone().into()),
        "\"FILL\" 0.0, \"wght\" 400.0, \"GRAD\" 0.0, \"opsz\" 48.0"
    );
    let explicit = icon
        .clone()
        .fill(0.5)
        .weight(300.)
        .grade(200.)
        .optical_size(48.);
    assert_eq!(
        &*styled(explicit.into()),
        "\"FILL\" 0.5, \"wght\" 300.0, \"GRAD\" 200.0, \"opsz\" 48.0"
    );
    let themed = |icon: GlyphIcon| {
        IconTheme::new(icon)
            .fill(0.2)
            .weight(3.)
            .grade(4.)
            .optical_size(5.)
            .into()
    };
    assert_eq!(
        &*styled(themed(icon.clone())),
        "\"FILL\" 0.2, \"wght\" 3.0, \"GRAD\" 4.0, \"opsz\" 5.0"
    );
    let overrides = icon.fill(0.6).weight(7.).grade(8.).optical_size(9.);
    assert_eq!(
        &*styled(themed(overrides)),
        "\"FILL\" 0.6, \"wght\" 7.0, \"GRAD\" 8.0, \"opsz\" 9.0"
    );
}

#[test]
fn custom_metadata_axes_are_preserved_without_duplicate_standard_axes() {
    use incular_text::FontVariation;
    let data =
        IconData::new(0x41).variations([FontVariation::weight(625.), FontVariation::width(87.5)]);
    let (tree, root) = mount(IconTheme::new(GlyphIcon::new(data)).grade(-32.));
    assert_eq!(
        glyph(&tree, root).unwrap().1.font_variations.as_deref(),
        Some("\"FILL\" 0.0, \"wght\" 625.0, \"GRAD\" -32.0, \"opsz\" 48.0, \"wdth\" 87.5")
    );
}

#[cfg(debug_assertions)]
#[test]
fn invalid_fill_weight_and_optical_values_trigger_debug_assertions() {
    let icon = || GlyphIcon::new(IconData::new(0x41));
    for bad in [-0.1, 1.1] {
        assert!(std::panic::catch_unwind(|| icon().fill(bad)).is_err());
    }
    for bad in [-0.1, 0.] {
        assert!(std::panic::catch_unwind(|| icon().weight(bad)).is_err());
        assert!(std::panic::catch_unwind(|| icon().optical_size(bad)).is_err());
    }
}

#[test]
#[ignore = "requires the pinned Flutter SDK variable font fixture"]
fn changing_icon_weight_changes_the_shaped_glyph_paint_instance() {
    use incular_text::TextEngine;
    let fixture = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-widgets")).join(
        "../../.tmp/flutter/engine/src/flutter/testing/resources/RobotoSlab-VariableFont_wght.ttf",
    );
    let mut text = TextEngine::new();
    assert!(text.register_font_bytes_as("ParityIconVariable", std::fs::read(fixture).unwrap()));
    let mut tree = WidgetTree::with_text_engine(text);
    let frame = |weight| {
        scene(
            Icon::from_data(IconData::new(u32::from('H')).font_family("ParityIconVariable"))
                .size(56.)
                .weight(weight),
        )
    };
    let root = tree.mount(frame(100.)).unwrap();
    let sample = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(WINDOW)).unwrap();
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|op| match op {
                PaintCommand::GlyphRun { run, .. } => Some((
                    run.font.id(),
                    run.font.location().clone(),
                    run.glyphs[0].id,
                    run.font_size,
                )),
                _ => None,
            })
            .expect("glyph")
    };
    let light = sample(&mut tree);
    tree.update(root, frame(900.)).unwrap();
    let heavy = sample(&mut tree);
    assert_eq!(light.0, heavy.0);
    assert_ne!(light.1, heavy.1);
    assert_eq!(light.2, heavy.2);
    assert_eq!(light.3, 56.);
    assert_eq!(heavy.3, 56.);
}

#[test]
fn icon_mirrors_only_directional_glyphs_in_the_resolved_right_to_left_direction() {
    use incular_config::Alignment;
    use incular_text::TextOverflow;

    fn mirror(tree: &WidgetTree, id: ElementId) -> Option<&RenderKind> {
        if let Some(render) = tree.render_id(id)
            && let Some(kind @ RenderKind::Transform { .. }) = tree.render_object_kind(render)
        {
            return Some(kind);
        }
        tree.children(id)?
            .iter()
            .find_map(|&child| mirror(tree, child))
    }

    use TextDirection::{Ltr, Rtl};
    for (ambient, explicit, directional, mirrored) in [
        (Ltr, None, true, false),
        (Rtl, None, true, true),
        (Rtl, Some(Ltr), true, false),
        (Ltr, Some(Rtl), true, true),
        (Rtl, None, false, false),
    ] {
        let mut icon = Icon::from_data(IconData::new(0x46).match_text_direction(directional));
        if let Some(explicit) = explicit {
            icon = icon.text_direction(explicit);
        }
        let keyed = Widget::from(icon).with_key("directional icon");
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(Directionality::new(ambient, Center::new(keyed)).into())
            .unwrap();
        tree.layout(Constraints::tight(WINDOW)).unwrap();
        let icon = tree.element_with_key(&"directional icon".into()).unwrap();
        assert_eq!(tree.element_bounds(icon).unwrap().size, Size::new(24., 24.));
        let text = glyph(&tree, root).unwrap().0;
        assert!(matches!(
            tree.render_object_kind(tree.render_id(text).unwrap()),
            Some(RenderKind::Text { text_direction, overflow: TextOverflow::Visible, .. })
                if *text_direction == explicit.unwrap_or(ambient)
        ));
        let transform = mirror(&tree, root);
        assert_eq!(transform.is_some(), mirrored);
        if let Some(RenderKind::Transform {
            transform,
            alignment,
            transform_hit_tests,
            ..
        }) = transform
        {
            assert_eq!(transform.coefficients()[..4], [-1., 0., 0., 1.]);
            assert_eq!(*alignment, Some(Alignment::CENTER));
            assert!(!transform_hit_tests);
        }
        assert_eq!(
            tree.paint()
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(
                    command, PaintCommand::PushTransform { transform }
                        if transform.coefficients()[..4] == [-1., 0., 0., 1.]
                )),
            mirrored,
        );
    }
}

#[test]
fn icon_without_glyph_data_still_requires_ambient_or_explicit_direction() {
    use incular_widgets::internal::TreeError;
    let mut tree = WidgetTree::new();
    assert!(matches!(
        tree.mount(Center::new(Icon::from_data(None)).into()),
        Err(TreeError::MissingDirectionality { widget: "Icon", .. })
    ));
    let icon = Widget::from(Icon::from_data(None).text_direction(TextDirection::Ltr))
        .with_key("empty icon");
    tree.mount(Center::new(icon).into()).unwrap();
    tree.layout(Constraints::tight(WINDOW)).unwrap();
    let icon = tree.element_with_key(&"empty icon".into()).unwrap();
    assert_eq!(tree.element_bounds(icon).unwrap().size, Size::new(24., 24.));
}

#[test]
fn clear_is_a_foreground_paint_and_keeps_normal_shadows_in_paint_order() {
    use incular_rendering::{BlendMode, Shadow};
    use incular_text::TextForegroundBlend;

    let shadow = Shadow::new(Color::WHITE, incular_core::Offset::new(4., 1.), 0.);
    let icon = || Icon::from_data(IconData::new(0x41));
    let mut icon = icon()
        .blend_mode(BlendMode::Clear)
        .expect("implemented clear coverage");
    icon = icon.shadows(vec![shadow]);
    let (mut tree, root) = mount(IconTheme::new(icon).opacity(0.5));
    let (_, style) = glyph(&tree, root).expect("retained icon text style");
    assert!(!style.has_explicit_color);
    assert_eq!(style.foreground, Some(Color::rgba(0, 0, 0, 128)));
    assert_eq!(style.foreground_blend, TextForegroundBlend::Clear);
    assert_eq!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::GlyphRun { color, .. } => Some(Some(*color)),
                PaintCommand::ClearGlyphRun { .. } => Some(None),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [Some(Color::WHITE), None],
    );

    let exact = GlyphIcon::new(IconData::new(0x41))
        .blend_mode(BlendMode::SrcOver)
        .unwrap();
    let (mut tree, root) = mount(exact);
    let (_, style) = glyph(&tree, root).unwrap();
    assert!(!style.has_explicit_color);
    assert_eq!(style.foreground_blend, TextForegroundBlend::SrcOver);
    assert_eq!(painted_glyph(&mut tree), (24., Color::BLACK));
    assert!(
        GlyphIcon::new(IconData::new(0x41))
            .blend_mode(BlendMode::SrcIn)
            .is_err()
    );
}

#[test]
fn identical_colors_with_different_foreground_blends_remain_separate_glyph_runs() {
    use incular_core::ChangeImpact;
    use incular_text::{TextForegroundBlend, TextSpan};
    use incular_widgets::RichText;

    let drawn = TextStyle::default().foreground(Color::BLACK);
    let cleared = drawn
        .clone()
        .foreground_with_blend(Color::BLACK, TextForegroundBlend::Clear);
    assert_eq!(drawn.change_impact(&cleared), ChangeImpact::Paint);
    assert_eq!(
        cleared
            .clone()
            .color(Color::WHITE)
            .effective_foreground_blend(),
        TextForegroundBlend::SrcOver
    );
    let spans = TextSpan::new("")
        .child(TextSpan::new("A").style(drawn))
        .child(TextSpan::new("B").style(cleared));
    let (mut tree, _) = mount(RichText::new(spans));
    let runs = tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some((false, run.glyphs.len())),
            PaintCommand::ClearGlyphRun { run } => Some((true, run.glyphs.len())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(runs, [(false, 1), (true, 1)]);
}

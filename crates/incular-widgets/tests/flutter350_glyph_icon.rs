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

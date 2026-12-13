use incular_config::{Constraints, Locale, LocalizationCatalog, TextDirection};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_text::{RichText, TextSpan, TextStyle, register_application_font_as};
use incular_widgets::{Center, Directionality, Localizations, Text, Widget, internal::WidgetTree};

const FAMILY: &str = "Incular Locale Probe";
const FONT: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/render_localized_fonts_test/LocaleProbe.ttf"
);

struct NoMessages;
impl LocalizationCatalog for NoMessages {
    fn supported_locales(&self) -> &[Locale] {
        &[]
    }

    fn message(&self, _: &Locale, _: &str) -> Option<&str> {
        None
    }
}

fn view(ambient: &str, explicit: Option<&str>) -> Widget {
    let mut text = Text::new("骨")
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::default().font_family(FAMILY).font_size(100.));
    if let Some(explicit) = explicit {
        text = text.locale(explicit.parse().unwrap());
    }
    Localizations::new(
        ambient.parse().unwrap(),
        NoMessages,
        Center::new(Widget::from(text).with_key("paragraph")),
    )
    .into()
}

fn painted_glyphs(tree: &mut WidgetTree) -> Vec<(u16, i32)> {
    let list = tree.paint();
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.iter()),
            _ => None,
        })
        .flatten()
        .map(|glyph| (glyph.id, glyph.advance.round() as i32))
        .collect()
}

#[test]
fn ambient_locale_updates_a_retained_paragraph_and_explicit_locale_overrides_it() {
    register_application_font_as(FAMILY, FONT.to_vec());
    let mut tree = WidgetTree::new();
    let first = view("ja", None);
    let root = tree.mount(first.clone()).unwrap();
    let mut previous_render = None;
    for (index, (descriptor, locale, glyph, advance)) in [
        (first, "ja", 2, 70),
        (view("zh-CN", None), "zh-CN", 3, 90),
        (view("zh-CN", Some("ja")), "ja", 2, 70),
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            tree.update(root, descriptor).unwrap();
        }
        tree.layout(Constraints::tight(Size::new(400., 200.)))
            .unwrap();
        let paragraph = tree.element_with_key(&"paragraph".into()).unwrap();
        let render = tree.render_id(paragraph).unwrap();
        if let Some(previous) = previous_render {
            assert_eq!(
                render, previous,
                "language changes must not remount the paragraph"
            );
        }
        previous_render = Some(render);
        assert_eq!(tree.paragraph_locale(paragraph), Some(locale));
        assert_eq!(painted_glyphs(&mut tree), [(glyph, advance)]);
    }
}

#[test]
fn a_rich_paragraph_never_inherits_the_first_spans_locale_on_untagged_siblings() {
    register_application_font_as(FAMILY, FONT.to_vec());
    let span = TextSpan::new("")
        .style(TextStyle::default().font_family(FAMILY).font_size(100.))
        .child(TextSpan::new("骨").style(TextStyle::default().locale("ja")))
        .child(TextSpan::new("骨"));
    let paragraph = Widget::from(RichText::new(span));
    let plain = || Directionality::new(TextDirection::Ltr, paragraph.clone());
    let mut native = WidgetTree::new();
    native.mount(plain().into()).unwrap();
    let bounds = Constraints::at_most(400., 200.);
    native.layout(bounds).unwrap();
    assert_eq!(painted_glyphs(&mut native), [(2, 70), (1, 60)]);

    let mut chinese = WidgetTree::new();
    chinese
        .mount(Localizations::new("zh-CN".parse().unwrap(), NoMessages, plain()).into())
        .unwrap();
    chinese.layout(bounds).unwrap();
    assert_eq!(painted_glyphs(&mut chinese), [(2, 70), (3, 90)]);
}

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Center, GlobalKey, RichParagraph, RichText, SizedBox, Text, TextSpan, Widget, WidgetSpan,
    internal::{Key, WidgetTree},
};

#[test]
fn text_and_rich_text_have_distinct_inline_child_lifetimes() {
    let global_key = Key::from(GlobalKey::new());
    let viewport = Constraints::tight(Size::new(800., 600.));
    for (key, use_global) in [(Key::from("local"), false), (global_key, true)] {
        let scene = |explicit, height| -> Widget {
            let span = TextSpan::new("").child(WidgetSpan::new(23));
            let child =
                Widget::from(SizedBox::new().width(40.).height(height)).with_key(key.clone());
            let widget: Widget = if explicit {
                RichParagraph::new(RichText::new(span))
                    .text_direction(TextDirection::Ltr)
                    .child(23, child)
                    .into()
            } else {
                Text::rich(span)
                    .text_direction(TextDirection::Ltr)
                    .inline_child(23, child)
                    .into()
            };
            Center::new(widget.with_key("paragraph")).into()
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false, 20.)).unwrap();
        let mut previous = None;
        let mut names = Vec::new();
        for (index, (explicit, height, switches)) in [
            (false, 20., false),
            (false, 24., false),
            (true, 24., true),
            (true, 20., false),
            (false, 20., true),
        ]
        .into_iter()
        .enumerate()
        {
            if index != 0 {
                tree.update(root, scene(explicit, height)).unwrap();
            }
            tree.layout(viewport).unwrap();
            let inline = tree.element_with_key(&key).unwrap();
            let paragraph = tree.element_with_key(&Key::from("paragraph")).unwrap();
            let render = tree.render_id(paragraph).unwrap();
            let rect = tree.element_bounds(inline).unwrap();
            assert_eq!(rect.size, Size::new(40., height));
            if let Some((old_inline, old_render, old_rect)) = previous {
                assert_eq!(old_inline != inline, switches && !use_global);
                assert_eq!(old_render != render, switches);
                if switches {
                    assert_eq!(old_rect, rect);
                }
            }
            names.push(tree.element_widget(paragraph).unwrap().debug_type_name());
            previous = Some((inline, render, rect));
        }
        assert_eq!(names, ["Text", "Text", "RichText", "RichText", "Text"]);
    }
}

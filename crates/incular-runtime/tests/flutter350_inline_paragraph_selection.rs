//! Selection and paint over fragments on either side of a Flutter WidgetSpan.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{RichText, TextRange, TextSpan, TextStyle};
use incular_widgets::{
    Align, Directionality, RichParagraph, SelectedContentRange, SelectionAreaController,
    SelectionEvent, SelectionResult, SelectionStatus, Text, TextGranularity, Widget, WidgetSpan,
    internal::{ElementId, Key},
};

const BEFORE: &str = "before the span";
const AFTER: &str = "after the span";
const SELECTED: Color = Color::from_argb32(0xaf6694e8);
const INLINE_SELECTED: Color = Color::from_argb32(0xafa85eec);

struct Scene {
    runtime: Runtime,
    area: SelectionAreaController,
    paragraph: ElementId,
    widget: ElementId,
}

impl Scene {
    fn new() -> Option<Self> {
        let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
        const FONT: &str = "FlutterTest inline paragraph selection";
        incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
        let style = TextStyle::new().font_family(FONT).font_size(14.);
        let content = TextSpan::new("")
            .style(style.clone())
            .child(TextSpan::new(BEFORE))
            .child(WidgetSpan::new(7))
            .child(TextSpan::new(AFTER));
        let inline = Widget::from(
            Text::new("widget")
                .selection_color(INLINE_SELECTED)
                .text_direction(TextDirection::Ltr)
                .style(style),
        )
        .with_key(Key::from("inline widget"));
        let paragraph = Widget::from(
            RichParagraph::new(RichText::new(content).selection_color(SELECTED)).child(7, inline),
        )
        .with_key(Key::from("paragraph"));
        let area = SelectionAreaController::new();
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                Widget::selection_area(
                    area.clone(),
                    Align::new(Alignment::TOP_LEFT, paragraph).into(),
                ),
            )
            .into(),
        )
        .unwrap();
        let _ = runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let paragraph = runtime
            .tree()
            .element_with_key(&Key::from("paragraph"))
            .unwrap();
        let widget = runtime
            .tree()
            .element_with_key(&Key::from("inline widget"))
            .unwrap();
        Some(Self {
            runtime,
            area,
            paragraph,
            widget,
        })
    }

    fn select_fragment(&mut self, index: usize, event: SelectionEvent) -> SelectionResult {
        self.runtime
            .tree_mut()
            .dispatch_paragraph_fragment_selection_event(self.paragraph, index, event)
            .unwrap()
    }

    fn picture(&mut self) -> DisplayList {
        self.runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap()
            .0
    }
}

#[test]
fn each_text_fragment_of_a_paragraph_with_a_widget_span_can_select_all() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    let slot = BEFORE.len() + '\u{fffc}'.len_utf8();
    let fragments = scene
        .runtime
        .tree()
        .paragraph_selection_fragments(scene.paragraph)
        .unwrap();
    assert_eq!(
        fragments,
        [
            TextRange::new(0, BEFORE.len()),
            TextRange::new(slot, slot + AFTER.len())
        ]
    );
    // Two parent fragments plus the independently selectable inline text.
    assert_eq!(scene.area.registered_child_count(), 3);

    for (index, content) in [(0, BEFORE), (1, AFTER)] {
        assert_eq!(
            scene.select_fragment(index, SelectionEvent::SelectAll),
            SelectionResult::None
        );
        let geometry = scene.area.selection_geometry();
        assert!(geometry.has_content);
        assert_eq!(geometry.status, SelectionStatus::Uncollapsed);
        assert_eq!(geometry.selection_rects.len(), 1);
        assert_eq!(scene.area.selected_text(), content);
    }
}

#[test]
fn selection_paint_does_not_cover_an_inline_widgets_box() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    let widget = scene.runtime.tree().element_bounds(scene.widget).unwrap();
    assert!(widget.size.width > 0.);
    assert_eq!(
        scene
            .runtime
            .tree_mut()
            .dispatch_paragraph_selection_event(scene.paragraph, SelectionEvent::SelectAll,),
        Some(SelectionResult::None)
    );
    assert_eq!(
        scene.area.selected_text(),
        "before the spanwidgetafter the span"
    );
    let picture = scene.picture();
    let highlights: Vec<_> = picture
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } if *color == SELECTED => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(highlights.len(), 2);
    let center_x = widget.origin.x + widget.size.width / 2.;
    assert!(
        highlights
            .iter()
            .all(|rect| center_x <= rect.origin.x || center_x >= rect.origin.x + rect.size.width)
    );
    let inline_highlights = picture
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == INLINE_SELECTED))
        .count();
    assert_eq!(inline_highlights, 1, "the child paints its own highlight");
    assert_eq!(
        scene.area.selection_geometry().selection_rects.len(),
        highlights.len() + inline_highlights
    );
}

#[test]
fn an_individual_fragment_does_not_walk_through_a_widget_span() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    let first = SelectionEvent::GranularlyExtend {
        forward: true,
        is_end: true,
        granularity: TextGranularity::Document,
    };
    assert_eq!(scene.select_fragment(0, first), SelectionResult::Next);
    assert_eq!(
        scene.area.selection().range,
        Some(SelectedContentRange::new(0, BEFORE.len()))
    );
    assert_eq!(scene.area.selected_text(), BEFORE);
    let other = SelectionEvent::SelectWord {
        position: Offset::new(-30., -30.),
    };
    assert!(
        scene
            .runtime
            .tree_mut()
            .dispatch_paragraph_fragment_selection_event(scene.paragraph, 10, other,)
            .is_none()
    );
}

//! Flutter 3.50.0 RenderParagraph registered selection and paint.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    Align, DefaultSelectionStyle, SelectionAreaController, Text, Widget,
    internal::{ElementId, Key},
};

const EXPECTED: Color = Color::from_argb32(0xaf6694e8);

fn style() -> Option<TextStyle> {
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    const FONT: &str = "FlutterTest paragraph selection";
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    Some(TextStyle::new().font_family(FONT).font_size(14.))
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

struct Scene {
    runtime: Runtime,
    controller: SelectionAreaController,
    paragraph: ElementId,
}

impl Scene {
    fn build(controller: &SelectionAreaController, color: Color, paragraph: Text) -> Widget {
        let paragraph = Widget::from(paragraph).with_key(Key::from("paragraph"));
        DefaultSelectionStyle::new(Widget::selection_area(
            controller.clone(),
            Align::new(Alignment::TOP_LEFT, paragraph).into(),
        ))
        .selection_color(color)
        .into()
    }

    fn new(paragraph: Text) -> Self {
        let controller = SelectionAreaController::new();
        let mut runtime = Runtime::new(Self::build(&controller, EXPECTED, paragraph)).unwrap();
        let list = frame(&mut runtime);
        assert!(rectangles(&list).is_empty(), "initial paint is unselected");
        let paragraph = runtime
            .tree()
            .element_with_key(&Key::from("paragraph"))
            .unwrap();
        Self {
            runtime,
            controller,
            paragraph,
        }
    }

    fn edges(&mut self, start_x: f32, end_x: f32) {
        assert!(self.runtime.tree_mut().selectable_text_set_selection(
            self.paragraph,
            Offset::new(start_x, 5.),
            false
        ));
        assert!(self.runtime.tree_mut().selectable_text_set_selection(
            self.paragraph,
            Offset::new(end_x, 5.),
            true
        ));
    }
}

fn rectangles(list: &DisplayList) -> Vec<(usize, Rect, Color)> {
    list.commands()
        .iter()
        .enumerate()
        .filter_map(|(index, command)| match command {
            PaintCommand::Rect { rect, color } => Some((index, *rect, *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_registered_paragraph_unregisters_when_its_text_becomes_empty() {
    let mut scene = Scene::new(Text::new("1234567").text_direction(TextDirection::Ltr));
    assert_eq!(scene.controller.registered_child_count(), 1);
    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .schedule_update(
            root,
            Scene::build(
                &scene.controller,
                EXPECTED,
                Text::new("").text_direction(TextDirection::Ltr),
            ),
        )
        .unwrap();
    let _ = frame(&mut scene.runtime);
    assert_eq!(
        scene
            .runtime
            .tree()
            .element_with_key(&Key::from("paragraph")),
        Some(scene.paragraph)
    );
    assert_eq!(scene.controller.registered_child_count(), 0);
}

#[test]
fn paragraph_selection_paints_the_exact_rect_and_color_before_glyphs() {
    let Some(style) = style() else { return };
    let mut scene = Scene::new(
        Text::new("1234567")
            .text_direction(TextDirection::Ltr)
            .style(style),
    );
    for (start, end, width) in [(14., 70., 56.), (28., 56., 28.)] {
        scene.edges(start, end);
        let list = frame(&mut scene.runtime);
        let rects = rectangles(&list);
        assert_eq!(rects.len(), 1);
        let (paint, rect, color) = rects[0];
        assert_eq!(
            rect,
            Rect::from_origin_size(Offset::new(start, 0.), Size::new(width, 14.))
        );
        assert_eq!(color, EXPECTED);
        let text = list
            .commands()
            .iter()
            .position(|command| matches!(command, PaintCommand::GlyphRun { .. }))
            .unwrap();
        assert!(paint < text);
    }
}

#[test]
fn a_word_gesture_on_a_chinese_paragraph_paints_a_nonempty_highlight() {
    let Some(style) = style() else { return };
    let mut scene = Scene::new(
        Text::new("你好")
            .text_direction(TextDirection::Ltr)
            .style(style),
    );
    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_select_word_at(scene.paragraph, Offset::new(7., 0.),)
            .is_some()
    );
    let list = frame(&mut scene.runtime);
    let rects = rectangles(&list);
    assert!(
        !rects.is_empty(),
        "selected content: {:?}",
        scene.controller.selected_content()
    );
    assert!(rects.iter().all(|(_, rect, color)| rect.size.width > 0.
        && rect.size.height > 0.
        && *color == EXPECTED));
}

#[test]
fn a_retained_paragraph_repaints_selection_color_by_explicit_ambient_default_priority() {
    let Some(style) = style() else {
        return;
    };
    let controller = SelectionAreaController::new();
    let amber = Color::from_argb32(0xafcc8800);
    let violet = Color::from_argb32(0x901144cc);
    let build = |ambient: Option<Color>, explicit: Option<Color>| -> Widget {
        let mut paragraph = Text::new("1234567")
            .text_direction(TextDirection::Ltr)
            .style(style.clone());
        if let Some(color) = explicit {
            paragraph = paragraph.selection_color(color);
        }
        let paragraph = Widget::from(paragraph).with_key(Key::from("paragraph"));
        let area = Widget::selection_area(
            controller.clone(),
            Align::new(Alignment::TOP_LEFT, paragraph).into(),
        );
        let mut scope = DefaultSelectionStyle::new(area);
        if let Some(color) = ambient {
            scope = scope.selection_color(color);
        }
        scope.into()
    };
    let mut runtime = Runtime::new(build(None, None)).unwrap();
    let _ = frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let paragraph = runtime
        .tree()
        .element_with_key(&Key::from("paragraph"))
        .unwrap();
    let bounds = runtime.tree().element_bounds(paragraph).unwrap();
    assert!(runtime.tree_mut().selectable_text_set_selection(
        paragraph,
        Offset::new(14., 5.),
        false
    ));
    assert!(runtime.tree_mut().selectable_text_set_selection(
        paragraph,
        Offset::new(70., 5.),
        true
    ));
    for (ambient, explicit, color) in [
        (None, None, Color::from_argb32(0x80808080)),
        (Some(amber), None, amber),
        (Some(amber), Some(violet), violet),
        (None, None, Color::from_argb32(0x80808080)),
    ] {
        runtime
            .schedule_update(root, build(ambient, explicit))
            .unwrap();
        let list = frame(&mut runtime);
        let rects = rectangles(&list);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].2, color);
        assert_eq!(runtime.tree().element_bounds(paragraph), Some(bounds));
        assert_eq!(controller.selected_text(), "2345");
    }
}

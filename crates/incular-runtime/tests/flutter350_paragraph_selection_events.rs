//! Exact Flutter 3.50.0 granular and directional RenderParagraph selections.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_text::{TextSelection, TextStyle};
use incular_widgets::{
    Align, SelectedContentRange, SelectionAreaController, SelectionEvent, SelectionExtendDirection,
    SelectionResult, SelectionStatus, Text, TextGranularity, Widget,
    internal::{ElementId, Key},
};

const TEXT: &str = "how are you\nI am fine\nThank you";

struct Scene {
    runtime: Runtime,
    controller: SelectionAreaController,
    paragraph: ElementId,
}

impl Scene {
    fn new() -> Option<Self> {
        Self::with_transform(None)
    }

    fn with_transform(matrix: Option<incular_core::Matrix4>) -> Option<Self> {
        let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
        const FONT: &str = "FlutterTest paragraph selection events";
        incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
        let controller = SelectionAreaController::new();
        let text = Text::new(TEXT)
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FONT).font_size(14.));
        let label = Widget::from(text).with_key(Key::from("paragraph"));
        let label = if let Some(matrix) = matrix {
            incular_widgets::Transform::from_matrix4(matrix, label)
                .unwrap()
                .into()
        } else {
            label
        };
        let mut runtime = Runtime::new(Widget::selection_area(
            controller.clone(),
            Align::new(Alignment::TOP_LEFT, label).into(),
        ))
        .unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let paragraph = runtime
            .tree()
            .element_with_key(&Key::from("paragraph"))
            .unwrap();
        assert_eq!(controller.registered_child_count(), 1);
        Some(Self {
            runtime,
            controller,
            paragraph,
        })
    }

    fn select(&mut self, start: usize, end: usize) {
        assert!(
            self.runtime
                .tree_mut()
                .selectable_text_select(self.paragraph, TextSelection::new(start, end))
        );
        self.range(start, end);
    }

    fn range(&self, start: usize, end: usize) {
        assert_eq!(
            self.controller.selection().range,
            Some(SelectedContentRange::new(start, end))
        );
        let expected = if start == end {
            SelectionStatus::Collapsed
        } else {
            SelectionStatus::Uncollapsed
        };
        assert_eq!(self.controller.selection().status, expected);
        assert_eq!(
            self.controller.selected_text(),
            &TEXT[start.min(end)..start.max(end)]
        );
    }

    fn send(&mut self, event: SelectionEvent) -> SelectionResult {
        self.runtime
            .tree_mut()
            .dispatch_paragraph_selection_event(self.paragraph, event)
            .unwrap()
    }

    fn extend(&mut self, forward: bool, granularity: TextGranularity) -> SelectionResult {
        self.send(SelectionEvent::GranularlyExtend {
            forward,
            is_end: true,
            granularity,
        })
    }

    fn move_edge(&mut self, direction: SelectionExtendDirection, dx: f32) {
        assert_eq!(
            self.send(SelectionEvent::DirectionallyExtend {
                dx,
                is_end: true,
                direction
            }),
            SelectionResult::End
        );
    }
}

#[test]
fn paragraph_extends_a_character_either_way() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    scene.select(4, 5);
    assert_eq!(
        scene.extend(true, TextGranularity::Character),
        SelectionResult::End
    );
    scene.range(4, 6);
    scene.extend(false, TextGranularity::Character);
    scene.range(4, 5);
}

#[test]
fn paragraph_extends_by_word_through_the_anchor() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    scene.select(4, 5);
    scene.extend(true, TextGranularity::Word);
    scene.range(4, 7);
    scene.extend(false, TextGranularity::Word);
    scene.range(4, 4);
    scene.extend(false, TextGranularity::Word);
    scene.range(4, 0);
}

#[test]
fn paragraph_extends_to_the_current_line_boundaries() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    scene.select(4, 5);
    scene.extend(true, TextGranularity::Line);
    scene.range(4, 11);
    scene.extend(false, TextGranularity::Line);
    scene.range(4, 0);
}

#[test]
fn document_granularity_reaches_both_edges_and_propagates() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    scene.select(14, 15);
    assert_eq!(
        scene.extend(true, TextGranularity::Document),
        SelectionResult::Next
    );
    scene.range(14, 31);
    assert_eq!(
        scene.extend(false, TextGranularity::Document),
        SelectionResult::Previous
    );
    scene.range(14, 0);
}

#[test]
fn a_new_granular_selection_starts_at_the_appropriate_edge() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    assert_eq!(scene.controller.selection().range, None);
    scene.extend(true, TextGranularity::Word);
    scene.range(0, 3);
    assert_eq!(scene.send(SelectionEvent::Clear), SelectionResult::None);
    assert_eq!(scene.controller.selection().range, None);
    scene.extend(false, TextGranularity::Word);
    scene.range(31, 28);
}

#[test]
fn directional_selection_can_move_down_and_up_at_the_same_visual_column() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    scene.select(14, 15);
    let dx = scene
        .controller
        .selection_geometry()
        .end_selection_point
        .unwrap()
        .local_position
        .x;
    scene.move_edge(SelectionExtendDirection::NextLine, dx);
    scene.range(14, 25);
    scene.move_edge(SelectionExtendDirection::PreviousLine, dx);
    scene.range(14, 15);
}

#[test]
fn a_new_directional_range_uses_the_first_or_last_line() {
    let Some(mut scene) = Scene::new() else {
        return;
    };
    let bounds = scene
        .runtime
        .tree()
        .element_bounds(scene.paragraph)
        .unwrap();
    let dx = bounds.origin.x + bounds.size.width / 2.;
    scene.move_edge(SelectionExtendDirection::Forward, dx);
    scene.range(0, 6);
    scene.send(SelectionEvent::Clear);
    scene.move_edge(SelectionExtendDirection::Backward, dx);
    scene.range(31, 28);
}

#[test]
fn character_pointer_updates_move_only_the_addressed_edge() {
    use incular_core::Offset;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FACE: &str = "FlutterTest character pointer updates";
    incular_text::register_application_font_as(FACE, std::fs::read(font).unwrap());
    for (text, direction) in [
        ("how are you", TextDirection::Ltr),
        ("שלום", TextDirection::Rtl),
    ] {
        let controller = SelectionAreaController::new();
        let label = Widget::from(
            Text::new(text)
                .text_direction(direction)
                .style(TextStyle::new().font_family(FACE).font_size(14.)),
        )
        .with_key(Key::from("character edge paragraph"));
        let mut runtime = Runtime::new(Widget::selection_area(
            controller.clone(),
            Align::new(Alignment::TOP_LEFT, label).into(),
        ))
        .unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let paragraph = runtime
            .tree()
            .element_with_key(&Key::from("character edge paragraph"))
            .unwrap();
        assert_eq!(controller.registered_child_count(), 1);
        let rect = runtime.tree().element_bounds(paragraph).unwrap();
        let mut send = |event| {
            runtime
                .tree_mut()
                .dispatch_paragraph_fragment_selection_event(paragraph, 0, event)
                .unwrap()
        };
        let edge = |x, y, is_end| SelectionEvent::CharacterEdgeUpdate {
            position: Offset::new(x, y),
            is_end,
        };
        if direction == TextDirection::Ltr {
            assert_eq!(
                send(SelectionEvent::SelectWord {
                    position: Offset::new(70., 7.)
                }),
                SelectionResult::End
            );
            assert_eq!(controller.selected_text(), "are");
            for (event, result, range, selected) in [
                (
                    edge(140., 7., true),
                    SelectionResult::End,
                    (4, 10),
                    "are yo",
                ),
                (
                    edge(15., 7., false),
                    SelectionResult::End,
                    (1, 10),
                    "ow are yo",
                ),
                (
                    edge(200., 7., true),
                    SelectionResult::Next,
                    (1, 11),
                    "ow are you",
                ),
                (
                    edge(200., -5., true),
                    SelectionResult::Previous,
                    (1, 0),
                    "h",
                ),
                (
                    edge(15., 100., false),
                    SelectionResult::Next,
                    (11, 0),
                    "how are you",
                ),
            ] {
                assert_eq!(send(event), result, "{event:?}");
                assert_eq!(controller.selected_text(), selected, "{event:?}");
                assert_eq!(
                    controller.selection().range,
                    Some(SelectedContentRange::new(range.0, range.1))
                );
            }
        } else {
            let y = rect.origin.y + rect.size.height / 2.;
            let left = rect.origin.x;
            let right = left + rect.size.width;
            send(edge(right - 0.5, y, false));
            assert_eq!(controller.selection().status, SelectionStatus::None);
            assert_eq!(controller.selection().range, None);
            send(SelectionEvent::Clear);
            send(edge(left + 0.5, y, true));
            assert_eq!(controller.selection().status, SelectionStatus::None);
            send(SelectionEvent::Clear);
            send(edge(right - 0.5, y, false));
            send(edge(left - 50., y, true));
            assert_eq!(controller.selection().status, SelectionStatus::Collapsed);
            assert_eq!(controller.selected_text(), "");
            send(edge(left + 0.5, y, true));
            assert_eq!(controller.selection().status, SelectionStatus::Uncollapsed);
            assert_eq!(controller.selected_text(), text);
        }
    }
}

#[test]
fn word_pointer_updates_keep_the_origin_word_when_moving_either_edge() {
    use incular_core::Offset;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FACE: &str = "FlutterTest word pointer updates";
    incular_text::register_application_font_as(FACE, std::fs::read(font).unwrap());
    let controller = SelectionAreaController::new();
    let label = Widget::from(
        Text::new("how are you")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FACE).font_size(14.)),
    )
    .with_key(Key::from("word edge paragraph"));
    let mut runtime = Runtime::new(Widget::selection_area(
        controller.clone(),
        Align::new(Alignment::TOP_LEFT, label).into(),
    ))
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let paragraph = runtime
        .tree()
        .element_with_key(&Key::from("word edge paragraph"))
        .unwrap();
    let mut send = |event| {
        runtime
            .tree_mut()
            .dispatch_paragraph_fragment_selection_event(paragraph, 0, event)
            .unwrap()
    };
    let edge = |x, is_end| SelectionEvent::WordEdgeUpdate {
        position: Offset::new(x, 7.),
        is_end,
    };
    let select = SelectionEvent::SelectWord {
        position: Offset::new(70., 7.),
    };
    for (event, result, start, end, selected) in [
        (select, SelectionResult::End, 4, 7, "are"),
        (edge(133., true), SelectionResult::Next, 4, 11, "are you"),
        (edge(21., true), SelectionResult::Previous, 7, 0, "how are"),
        (edge(77., true), SelectionResult::End, 7, 4, "are"),
        (edge(7., false), SelectionResult::Previous, 0, 7, "how are"),
        (edge(133., false), SelectionResult::Next, 11, 4, "are you"),
    ] {
        assert_eq!(send(event), result, "{event:?}");
        assert_eq!(controller.selected_text(), selected, "{event:?}");
        assert_eq!(
            controller.selection().range,
            Some(SelectedContentRange::new(start, end)),
            "{event:?}"
        );
    }
    send(SelectionEvent::Clear);
    assert_eq!(send(edge(77., false)), SelectionResult::End);
    assert_eq!(controller.selection().range, None);
    assert_eq!(send(edge(133., true)), SelectionResult::Next);
    assert_eq!(controller.selected_text(), " you");
    assert_eq!(
        controller.selection().range,
        Some(SelectedContentRange::new(7, 11))
    );
}

#[test]
fn directional_baseline_uses_the_full_paint_transform_inverse() {
    use SelectionExtendDirection::{Forward, NextLine, PreviousLine};
    use incular_core::Matrix4;

    for (name, matrix, steps) in [
        ("flat", Matrix4::IDENTITY, [3, 15, 3]),
        (
            "perspective",
            {
                let mut columns = *Matrix4::IDENTITY.columns();
                columns[3] = 0.01;
                Matrix4::from_columns(columns)
            },
            [6, 18, 6],
        ),
        (
            "opposite perspective",
            {
                let mut columns = *Matrix4::IDENTITY.columns();
                columns[3] = -0.01;
                Matrix4::from_columns(columns)
            },
            [2, 14, 2],
        ),
        (
            "depth mixing",
            {
                let mut columns = *Matrix4::IDENTITY.columns();
                columns[8] = 1.;
                columns[2] = 0.5;
                Matrix4::from_columns(columns)
            },
            [6, 18, 6],
        ),
    ] {
        let Some(mut scene) = Scene::with_transform(Some(matrix)) else {
            return;
        };
        scene.select(0, 3);
        for (direction, end) in [Forward, NextLine, PreviousLine].into_iter().zip(steps) {
            assert_eq!(
                scene.send(SelectionEvent::DirectionallyExtend {
                    dx: 45.,
                    is_end: true,
                    direction
                }),
                SelectionResult::End,
                "{name} {direction:?}"
            );
            assert_eq!(
                scene.controller.selection().range,
                Some(SelectedContentRange::new(0, end)),
                "{name} {direction:?}"
            );
        }
    }
}

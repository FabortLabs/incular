//! Flutter's Material `TextSelectionToolbar` (Android): a filled, elevated
//! pill of buttons placed by `TextSelectionToolbarLayoutDelegate`, above the
//! anchor when it fits under the top padding and below it otherwise. The
//! toolbar must paint its surface even when no `Theme` is above it, as in an
//! app without a Material theme scope.

use incular_config::{Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, Transform,
};
use incular_material::{TextField, TextSelectionToolbar, Theme, ThemeData};
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Align, Alignment, Directionality, Padding, SizedBox, Widget};
use std::time::{Duration, Instant};

const SCREEN: Size = Size {
    width: 400.,
    height: 300.,
};

fn toolbar(anchor_above: Offset, anchor_below: Offset) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        TextSelectionToolbar::new(
            anchor_above,
            anchor_below,
            vec![
                SizedBox::from_dimensions(Some(60.), Some(30.), None::<Widget>).into(),
                SizedBox::from_dimensions(Some(60.), Some(30.), None::<Widget>).into(),
            ],
        ),
    )
    .into()
}

/// Every solid rectangle, in global coordinates, with its colour. Only
/// translations are tracked, which is all the toolbar's layout uses.
fn solid_rects(list: &incular_rendering::DisplayList) -> Vec<(Rect, Color)> {
    let mut stack = vec![Transform::IDENTITY];
    let mut rects = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let current = *stack.last().expect("transform stack");
                stack.push(current.then(*transform));
            }
            PaintCommand::PopTransform => {
                stack.pop();
            }
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(color),
            } => {
                let current = *stack.last().expect("transform stack");
                rects.push((current.transform_rect_bbox(rrect.rect), *color));
            }
            _ => {}
        }
    }
    rects
}

fn painted_toolbar(anchor_above: Offset, anchor_below: Offset) -> Vec<(Rect, Color)> {
    let mut runtime = Runtime::new(toolbar(anchor_above, anchor_below)).expect("runtime");
    let (list, _) = runtime
        .run_frame(Constraints::tight(SCREEN))
        .expect("frame");
    solid_rects(&list)
        .into_iter()
        .filter(|(rect, _)| rect.size.height == 44.)
        .collect()
}

#[test]
fn toolbar_paints_a_filled_surface_without_a_theme() {
    let rects = painted_toolbar(Offset::new(200., 200.), Offset::new(200., 220.));
    let (_, color) = rects.first().copied().expect("toolbar surface");
    // Flutter's default light surface is Colors.white.
    assert_eq!(color, Color::WHITE);
}

#[test]
fn toolbar_sits_above_the_anchor_when_it_fits() {
    let rects = painted_toolbar(Offset::new(200., 200.), Offset::new(200., 220.));
    let (rect, _) = rects[0];
    // The bottom sits _kToolbarContentDistance (8) above the anchor.
    assert_eq!(rect.origin.y + rect.size.height, 192.);
    assert_eq!(rect.origin.y, 148.);
}

#[test]
fn toolbar_flips_below_the_anchor_without_room_above() {
    // 30 - 2 * 8 - 8 (screen padding) = 6 pixels above: too little for 44.
    let rects = painted_toolbar(Offset::new(200., 30.), Offset::new(200., 60.));
    let (rect, _) = rects[0];
    // The top sits kToolbarContentDistanceBelow (20) below the anchor.
    assert_eq!(rect.origin.y, 80.);
}

/// An Android text field whose word was long-pressed, with its toolbar up.
struct SelectedWord {
    runtime: Runtime,
    text: TextEditingController,
    started: Instant,
    elapsed: u64,
}

impl SelectedWord {
    fn new() -> Self {
        Self::with_actions(&[])
    }

    /// Other apps offer `actions` for the selected text.
    fn with_actions(actions: &[&str]) -> Self {
        let text = TextEditingController::with_text("translate this word");
        let field = TextField::new(text.clone()).size(Size::new(320., 50.));
        let page = Theme::new(
            ThemeData::light().with_platform(TargetPlatform::Android),
            Align::new(
                Alignment::TOP_LEFT,
                Padding::new(EdgeInsets::only(16., 100., 0., 0.), field),
            ),
        );
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, page).into()).expect("runtime");
        runtime.set_text_target_platform(TargetPlatform::Android);
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        runtime.set_process_text_actions(
            actions
                .iter()
                .map(|label| incular_platform::ProcessTextAction {
                    id: (*label).to_owned(),
                    label: (*label).to_owned(),
                })
                .collect(),
        );
        let mut this = Self {
            runtime,
            text,
            started: Instant::now(),
            elapsed: 0,
        };
        this.frames(1);
        let word = Offset::new(60., 125.);
        this.touch(PointerPhase::Down, word);
        this.frames(40);
        this.touch(PointerPhase::Up, word);
        this.frames(20);
        assert_eq!(this.text.selection(), this.word());
        this
    }

    fn word(&self) -> TextSelection {
        TextSelection { base: 0, extent: 9 }
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.elapsed += 16;
            let now = self.started + Duration::from_millis(self.elapsed);
            self.runtime
                .run_frame_at(Constraints::tight(SCREEN), now)
                .expect("frame");
        }
    }

    fn touch(&mut self, phase: PointerPhase, position: Offset) {
        let released = matches!(phase, PointerPhase::Up);
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: if released { 0 } else { PRIMARY_POINTER_BUTTON },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position,
            },
            self.started + Duration::from_millis(self.elapsed),
        );
    }

    /// The middle of the toolbar button with this label, while one is up.
    fn button(&self, label: &str) -> Option<Offset> {
        let semantics = self.runtime.tree().semantics();
        let node = semantics
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.label.as_deref() == Some(label))?;
        let Rect { origin, size } = node.bounds;
        Some(origin + Offset::new(size.width / 2., size.height / 2.))
    }
}

/// The toolbar mounts below its field, whose own tap must not see the press.
#[test]
fn a_toolbar_button_over_its_field_takes_the_tap() {
    let mut page = SelectedWord::new();
    let share = page.button("Share").expect("the toolbar is up");
    page.touch(PointerPhase::Down, share);
    page.frames(2);
    page.touch(PointerPhase::Up, share);
    page.frames(2);
    let requests = page.runtime.take_text_selection_actions();
    let [request] = &requests[..] else {
        panic!("one share request: {requests:?}")
    };
    assert_eq!(request.text, "translate");
    assert_eq!(page.text.selection(), page.word());

    let all = page.button("Select all").expect("the toolbar stays");
    page.touch(PointerPhase::Down, all);
    page.frames(2);
    page.touch(PointerPhase::Up, all);
    page.frames(2);
    assert_eq!(page.text.selection().extent, "translate this word".len());
}

/// More buttons than fit scroll sideways, and a swipe presses none of them.
#[test]
fn a_toolbar_wider_than_the_screen_scrolls() {
    let mut page = SelectedWord::with_actions(&["Translate", "Read aloud", "Ask somebody"]);
    let before = page.button("Select all").expect("the toolbar is up");
    page.touch(PointerPhase::Down, before);
    for step in 1..=8 {
        page.frames(1);
        page.touch(
            PointerPhase::Move,
            before - Offset::new(step as f32 * 12., 0.),
        );
    }
    page.frames(1);
    page.touch(PointerPhase::Up, before - Offset::new(96., 0.));
    page.frames(4);
    let after = page.button("Select all").expect("the toolbar stays");
    assert!(after.x < before.x - 40., "{before:?} -> {after:?}");
    assert_eq!(page.text.selection(), page.word());
}

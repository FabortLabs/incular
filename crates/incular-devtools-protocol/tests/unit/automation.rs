use super::*;

#[test]
fn action_limits_use_bytes_and_reject_invalid_coordinates() {
    assert!(
        !AutomationAction::Tap {
            target: TapTarget::Label {
                label: "é".repeat(MAX_LABEL_BYTES)
            }
        }
        .valid()
    );
    assert!(
        !AutomationAction::Tap {
            target: TapTarget::Point { x: f32::NAN, y: 0. }
        }
        .valid()
    );
    assert!(
        !AutomationAction::Scroll {
            dx: 10_001.,
            dy: 0.,
            position: None
        }
        .valid()
    );
    assert!(
        !AutomationAction::Screenshot {
            max_side: MAX_SCREENSHOT_SIDE + 1
        }
        .valid()
    );
    assert!(
        AutomationAction::TypeText {
            text: "t".repeat(MAX_INPUT_BYTES),
            label: None
        }
        .valid()
    );
    assert!(
        !AutomationAction::TypeText {
            text: "é".repeat(MAX_INPUT_BYTES),
            label: None
        }
        .valid()
    );
    assert_eq!(bounded_data("a\né🙂", 4), "a é");
}

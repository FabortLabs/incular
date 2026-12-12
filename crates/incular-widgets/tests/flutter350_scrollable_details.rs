//! ScrollableDetails defaults and diagnostics from Flutter 3.50.0.
use incular_config::{AxisDirection, Clip};
use incular_scroll::{ScrollController, ScrollPhysics, SnapPhysics};
use incular_widgets::{ScrollableDetails, ScrollableDetailsUpdate};
use std::hash::{Hash, Hasher};

fn hash<T: Hash>(value: &T) -> u64 {
    let mut state = std::hash::DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}

fn with_physics() -> ScrollableDetails {
    ScrollableDetails {
        direction: AxisDirection::Down,
        controller: Some(ScrollController::new()),
        physics: Some(ScrollPhysics::ALWAYS_SCROLLABLE),
        decoration_clip_behavior: Some(Clip::HardEdge),
    }
}

/// scrollable_helpers_test.dart:29.
#[test]
fn copy_preserves_hash_and_controller_identity_then_replaces_explicit_fields() {
    let details = with_physics();
    let copy = details.copy_with(Default::default());
    assert_eq!(details, copy);
    assert_eq!(hash(&details), hash(&copy));

    let changed = copy.copy_with(ScrollableDetailsUpdate {
        direction: Some(AxisDirection::Left),
        physics: Some(ScrollPhysics::CLAMPING),
        decoration_clip_behavior: Some(Clip::None),
        ..Default::default()
    });
    assert_eq!(
        changed,
        ScrollableDetails {
            direction: AxisDirection::Left,
            controller: details.controller.clone(),
            physics: Some(ScrollPhysics::CLAMPING),
            decoration_clip_behavior: Some(Clip::None),
        }
    );
    assert_ne!(changed, details);
    assert_eq!(details.direction, AxisDirection::Down);
}

// The pinned matcher treats the short identity hashes as incidental.
fn hide_hashes(mut value: &str) -> String {
    let mut out = String::new();
    while let Some((leading, suffix)) = value.split_once('#') {
        out.push_str(leading);
        let (id, rest) = suffix.split_at(5);
        assert!(id.bytes().all(|digit| digit.is_ascii_hexdigit()));
        out.push_str("#00000");
        value = rest;
    }
    out.push_str(value);
    out
}

/// scrollable_helpers_test.dart:58.
#[test]
fn details_describe_only_present_fields_in_flutter_order() {
    assert_eq!(
        hide_hashes(&ScrollableDetails::new(AxisDirection::Right).to_string()),
        "ScrollableDetails#00000(axisDirection: AxisDirection.right)"
    );
    assert_eq!(
        hide_hashes(&with_physics().to_string()),
        concat!(
            "ScrollableDetails#00000(axisDirection: AxisDirection.down, ",
            "scroll controller: ScrollController#00000(no clients), ",
            "scroll physics: AlwaysScrollableScrollPhysics, ",
            "decorationClipBehavior: Clip.hardEdge)"
        )
    );
}

/// scrollable_helpers_test.dart:84.
#[test]
#[expect(deprecated, reason = "verify legacy decoration clipping")]
fn legacy_and_current_clip_api_reach_the_same_field() {
    let old = ScrollableDetails::new(AxisDirection::Right).with_clip_behavior(Clip::HardEdge);
    let new =
        ScrollableDetails::new(AxisDirection::Right).with_decoration_clip_behavior(Clip::HardEdge);
    assert_eq!(old, new);
    for details in [old, new] {
        assert_eq!(details.clip_behavior(), Some(Clip::HardEdge));
        assert_eq!(details.decoration_clip_behavior, Some(Clip::HardEdge));
    }
}

#[test]
fn scroll_physics_hash_respects_equal_signed_zero_snap_extents() {
    let mut negative = ScrollPhysics::CLAMPING;
    let mut positive = ScrollPhysics::CLAMPING;
    negative.snap = SnapPhysics::FixedExtent { extent: -0. };
    positive.snap = SnapPhysics::FixedExtent { extent: 0. };
    assert_eq!(negative, positive);
    assert_eq!(hash(&negative), hash(&positive));
}

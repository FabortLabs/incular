use std::{cell::RefCell, rc::Rc};

use incular_config::TargetPlatform;
use incular_widgets::{
    ContextMenuButtonKind as Kind, SelectableRegion, SelectionGeometry, SelectionStatus,
};

#[test]
fn custom_selectable_menu_only_dispatches_the_available_actions_in_platform_order() {
    for (target, status, content, include_share, expected) in [
        (
            TargetPlatform::Android,
            SelectionStatus::None,
            false,
            true,
            &[][..],
        ),
        (
            TargetPlatform::Android,
            SelectionStatus::None,
            true,
            true,
            &[Kind::SelectAll],
        ),
        (
            TargetPlatform::Android,
            SelectionStatus::Collapsed,
            true,
            true,
            &[Kind::SelectAll],
        ),
        (
            TargetPlatform::Android,
            SelectionStatus::Uncollapsed,
            true,
            false,
            &[Kind::Copy, Kind::SelectAll],
        ),
        (
            TargetPlatform::Android,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::Share, Kind::SelectAll],
        ),
        (
            TargetPlatform::Fuchsia,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::SelectAll],
        ),
        (
            TargetPlatform::Ios,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::SelectAll],
        ),
        (
            TargetPlatform::Linux,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::SelectAll],
        ),
        (
            TargetPlatform::MacOs,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::SelectAll],
        ),
        (
            TargetPlatform::Windows,
            SelectionStatus::Uncollapsed,
            true,
            true,
            &[Kind::Copy, Kind::SelectAll],
        ),
    ] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let record = |kind| {
            let calls = Rc::clone(&calls);
            move || calls.borrow_mut().push(kind)
        };
        let items = SelectableRegion::get_selectable_button_items(
            &SelectionGeometry {
                status,
                has_content: content,
                ..Default::default()
            },
            target,
            record(Kind::Copy),
            record(Kind::SelectAll),
            include_share.then(|| record(Kind::Share)),
        );
        assert!(calls.borrow().is_empty());
        assert_eq!(
            items.iter().map(|item| item.kind()).collect::<Vec<_>>(),
            expected
        );
        for item in items {
            item.press();
        }
        assert_eq!(calls.borrow().as_slice(), expected);
    }
}

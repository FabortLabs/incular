//! SingleChildScrollView's primary controller must be resolved at mount.

use std::{cell::Cell, rc::Rc};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_widgets::{
    Builder, Directionality, ListView, PrimaryScrollController, ScrollBehavior,
    ScrollConfiguration, SingleChildScrollView, SizedBox, Widget, internal::WidgetTree,
};

fn mount(
    platform: TargetPlatform,
    controller: &ScrollController,
    view: impl Into<Widget>,
) -> WidgetTree {
    let scope = PrimaryScrollController::new(controller.clone(), view);
    let configured =
        ScrollConfiguration::new(scope).behavior(ScrollBehavior::new().platform(platform));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, configured).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree
}

#[test]
fn explicit_primary_attaches_the_scope_controller_even_on_desktop() {
    let controller = ScrollController::new();
    let _tree = mount(
        TargetPlatform::Linux,
        &controller,
        SingleChildScrollView::new(SizedBox::new().height(2000.)).primary(true),
    );
    assert!(controller.has_clients());
    assert_eq!(controller.max_offset(), 1400.);
}

#[test]
fn automatic_single_child_primary_selects_the_scope_only_on_mobile() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for (platform, inherits) in [
        (Android, true),
        (Ios, true),
        (Fuchsia, true),
        (Linux, false),
        (MacOs, false),
        (Windows, false),
    ] {
        let controller = ScrollController::new();
        let _tree = mount(
            platform,
            &controller,
            SingleChildScrollView::new(SizedBox::shrink()),
        );
        assert_eq!(controller.has_clients(), inherits, "{platform:?}");
    }
}

#[test]
fn a_primary_single_child_view_hides_the_scope_from_its_nested_list() {
    let controller = ScrollController::new();
    let found = Rc::new(Cell::new(None));
    let inner = ListView::new([Builder::new({
        let found = found.clone();
        move |context| {
            found.set(Some(PrimaryScrollController::maybe_of(context).is_some()));
            SizedBox::new().height(600.).into()
        }
    })])
    .primary(true);
    let child = SizedBox::new().height(200.).child(inner);
    let _tree = mount(
        TargetPlatform::Linux,
        &controller,
        SingleChildScrollView::new(child).primary(true),
    );
    assert!(controller.has_clients());
    assert_eq!(
        controller.max_offset(),
        0.,
        "only the outer view owns the primary position"
    );
    assert_eq!(
        found.get(),
        Some(false),
        "the nested view cannot inherit the same position"
    );
}

#[test]
fn a_horizontal_mode_or_explicit_local_controller_does_not_inherit_automatically() {
    let primary = ScrollController::new();
    let local = ScrollController::new();
    let horizontal =
        SingleChildScrollView::new(SizedBox::new().width(1600.)).scroll_direction(Axis::Horizontal);
    let with_local =
        SingleChildScrollView::new(SizedBox::new().height(1600.)).controller(local.clone());
    let a = mount(TargetPlatform::Android, &primary, horizontal);
    assert!(!primary.has_clients());
    drop(a);
    let _b = mount(TargetPlatform::Android, &primary, with_local);
    assert!(!primary.has_clients());
    assert!(local.has_clients());
    assert_eq!(local.max_offset(), 1000.);
}

#[test]
fn switching_platform_rebinds_the_mounted_single_child_view() {
    let inherited = ScrollController::new();
    let scope_seen_from_child = Rc::new(Cell::new(None));
    let scene = |platform| {
        let capture = scope_seen_from_child.clone();
        let body = Builder::new(move |context| {
            capture.set(Some(PrimaryScrollController::maybe_of(context).is_some()));
            SizedBox::new().height(1200.).into()
        });
        let primary =
            PrimaryScrollController::new(inherited.clone(), SingleChildScrollView::new(body));
        let configuration =
            ScrollConfiguration::new(primary).behavior(ScrollBehavior::new().platform(platform));
        Widget::from(Directionality::new(TextDirection::Ltr, configuration))
    };
    let size = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TargetPlatform::Linux)).unwrap();
    tree.layout(size).unwrap();
    assert!(!inherited.has_clients());
    assert_eq!(scope_seen_from_child.get(), Some(true));

    tree.update(root, scene(TargetPlatform::Android)).unwrap();
    tree.layout(size).unwrap();
    assert!(inherited.has_clients());
    assert_eq!(scope_seen_from_child.get(), Some(false));
    assert_eq!(inherited.max_offset(), 600.);

    tree.update(root, scene(TargetPlatform::Linux)).unwrap();
    tree.layout(size).unwrap();
    assert!(!inherited.has_clients());
    assert_eq!(scope_seen_from_child.get(), Some(true));
}

#[test]
fn the_primary_argument_stays_unset_for_both_axes_and_an_explicit_controller() {
    let view = || SingleChildScrollView::new(SizedBox::shrink());
    assert_eq!(view().primary_value(), None);
    assert_eq!(
        view().scroll_direction(Axis::Horizontal).primary_value(),
        None
    );
    assert_eq!(
        view().controller(ScrollController::new()).primary_value(),
        None
    );
    assert_eq!(view().primary(true).primary_value(), Some(true));
    assert_eq!(view().primary(false).primary_value(), Some(false));
}

#[test]
fn page_storage_uses_the_selected_primary_controller() {
    use incular_widgets::{PageStorage, PageStorageBucket, PageStorageKey};

    let controller = ScrollController::new();
    let key = PageStorageKey::new("retained-box-scroll");
    let bucket = PageStorageBucket::default();
    bucket.write_state(&key, 85.);
    let view = SingleChildScrollView::new(SizedBox::new().height(1600.))
        .primary(true)
        .page_storage_key(key.clone());
    let root = PageStorage::with_bucket(bucket.clone(), view);
    let mut tree = mount(TargetPlatform::Linux, &controller, root);
    assert_eq!(controller.offset(), 85.);
    assert!(controller.jump_to(190.));
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        bucket.read_state(&key).and_then(|value| value.as_f64()),
        Some(190.)
    );
}

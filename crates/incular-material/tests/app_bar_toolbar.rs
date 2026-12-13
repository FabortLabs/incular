//! AppBar toolbar horizontal composition honesty.
//!
//! The title gap, leading placeholder, centering, flexible background, and
//! elevation shadow must all reach retained geometry, paint, hit testing, or
//! semantics. Clocks are unnecessary here; layout plus semantic snapshots
//! decide everything deterministically.

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_material::AppBar;
use incular_runtime::Runtime;
use incular_semantics::Role;
use incular_widgets::{Directionality, Semantics, TextDirection, Widget};

fn marker(label: &str, size: Size) -> Widget {
    Semantics::new(Widget::box_(size, Color::WHITE))
        .role(Role::Group)
        .label(label)
        .into()
}

fn mount_bar(bar: AppBar) -> Runtime {
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, bar).into()).expect("mount");
    runtime
        .run_frame(Constraints::tight(Size::new(200., 40.)))
        .expect("frame");
    runtime
}

fn bounds(runtime: &Runtime, label: &str) -> incular_core::Rect {
    runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some(label)).then_some(node.bounds))
        .expect("labeled slot")
}

#[test]
fn title_spacing_separates_title_from_leading() {
    // Flutter's toolbar is unpadded and its Material 3 leading is tightly
    // `_kLeadingWidth` (56) wide and toolbar-tall. The title begins one
    // leading width plus `middleSpacing` (16 by default) later.
    for (spacing, title_x) in [(None, 72.), (Some(0.), 56.), (Some(32.), 88.)] {
        let mut bar = AppBar::new(marker("Title", Size::new(40., 20.))).toolbar_height(40.);
        if let Some(spacing) = spacing {
            bar = bar.title_spacing(spacing);
        }
        let runtime = mount_bar(bar.leading(marker("Lead", Size::new(10., 20.))));
        let title = bounds(&runtime, "Title");
        let lead = bounds(&runtime, "Lead");
        assert_eq!(lead.origin.x, 0.);
        assert_eq!(lead.size, Size::new(56., 40.));
        assert_eq!(
            title.origin.x, title_x,
            "title_spacing {spacing:?} must offset the title from the leading edge"
        );
        assert_eq!(title.size, Size::new(40., 20.));
    }
}

#[test]
fn title_spacing_updates_after_rebuild() {
    use incular_core::Offset;

    let bar = || {
        AppBar::new(marker("Title", Size::new(40., 20.)))
            .toolbar_height(40.)
            .leading(marker("Lead", Size::new(10., 20.)))
            .title_spacing(0.)
    };
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, bar()).into()).expect("mount");
    runtime
        .run_frame(Constraints::tight(Size::new(200., 40.)))
        .expect("frame");
    assert_eq!(bounds(&runtime, "Title").origin.x, 56.);

    // Rebuilding spacing, leading width, and title content together must
    // move the retained slots without remounting: every option is mutable
    // through the descriptor.
    let scope = runtime.tree().root().expect("root");
    let root = runtime
        .tree()
        .children(scope)
        .and_then(|children| children.first().copied())
        .expect("directionality child");
    runtime
        .schedule_update(
            root,
            AppBar::new(marker("Title2", Size::new(60., 20.)))
                .toolbar_height(40.)
                .leading(marker("Lead", Size::new(10., 20.)))
                .leading_width(24.)
                .title_spacing(32.)
                .into(),
        )
        .expect("update");
    runtime
        .run_frame(Constraints::tight(Size::new(200., 40.)))
        .expect("frame");
    assert_eq!(bounds(&runtime, "Lead").size.width, 24.);
    let title = bounds(&runtime, "Title2");
    assert_eq!(title.origin.x, 24. + 32.);
    assert_eq!(title.size.width, 60.);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .all(|(_, node)| node.label.as_deref() != Some("Title")),
        "the replaced title must be gone"
    );
    // The moved title must hit-test at its new center.
    let center = Offset::new(
        title.origin.x + title.size.width / 2.,
        title.origin.y + title.size.height / 2.,
    );
    assert!(
        runtime.tree().hit_test(center).is_some(),
        "rebuilt title must hit at its new position"
    );
}

#[test]
fn leading_width_and_imply_place_title_deterministically() {
    // No explicit leading: the implied placeholder reserves leading_width,
    // then the default title gap applies.
    let runtime = mount_bar(
        AppBar::new(marker("Title", Size::new(40., 20.)))
            .toolbar_height(40.)
            .leading_width(50.),
    );
    assert_eq!(bounds(&runtime, "Title").origin.x, 66.);

    // Opting out removes the placeholder: only the gap remains.
    let runtime = mount_bar(
        AppBar::new(marker("Title", Size::new(40., 20.)))
            .toolbar_height(40.)
            .automatically_imply_leading(false),
    );
    assert_eq!(bounds(&runtime, "Title").origin.x, 16.);
}

#[test]
fn center_title_keeps_centered_composition() {
    // Centered contract: with no side slots the title is centered in the
    // full 200px width, the spacing kept as the minimum gap on each side:
    // (200 - 40) / 2 = 80.
    let runtime = mount_bar(
        AppBar::new(marker("Title", Size::new(40., 20.)))
            .toolbar_height(40.)
            .center_title(true),
    );
    assert_eq!(bounds(&runtime, "Title").origin.x, 80.);
}

#[test]
fn long_title_does_not_displace_fitting_actions() {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_widgets::internal::ActionSurface;
    use std::{cell::Cell, rc::Rc};

    // Fixed slots are reserved before the title gets space: the 56px leading
    // slot plus two 20px actions leave the title cell at 56..160, so the
    // actions sit at 160..180 and 180..200 whatever the title measures.
    let layout_with_title = |title_w: f32| {
        let hits = Rc::new(Cell::new(0));
        let action = |label: &str, bit: i32| {
            let observed = hits.clone();
            ActionSurface::new(label)
                .size(Size::new(20., 20.))
                .on_click(move || observed.set(observed.get() | bit))
        };
        let widget: Widget = AppBar::new(marker("Title", Size::new(title_w, 20.)))
            .toolbar_height(40.)
            .leading(marker("Lead", Size::new(10., 20.)))
            .actions([action("A1", 1), action("A2", 2)])
            .into();
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).expect("mount");
        runtime
            .run_frame(Constraints::tight(Size::new(200., 40.)))
            .expect("frame");
        (runtime, hits)
    };
    let (short, _) = layout_with_title(40.);
    let short_a1 = bounds(&short, "A1");
    let short_a2 = bounds(&short, "A2");
    assert_eq!(short_a1.origin.x, 160.);
    assert_eq!(short_a2.origin.x, 180.);
    assert_eq!(bounds(&short, "Title").origin.x, 72.);

    // A 200px title is constrained to the title cell less `middleSpacing`
    // on both sides (Flutter's `size.width - leadingWidth - trailingWidth -
    // middleSpacing * 2` = 72px) instead of pushing the actions out: action
    // bounds must be identical, and the title starts at the exact spacing.
    let (mut long, hits) = layout_with_title(200.);
    assert_eq!(
        bounds(&long, "A1"),
        short_a1,
        "a long title must not move fitting actions"
    );
    assert_eq!(
        bounds(&long, "A2"),
        short_a2,
        "a long title must not move fitting actions"
    );
    let title = bounds(&long, "Title");
    assert_eq!(title.origin.x, 72.);
    assert_eq!(title.size.width, 72.);
    // Targeted clicks must still reach the actual actions through the
    // overlapping title: a bare hit-test hit could be the background.
    for (label, bit) in [("A1", 1), ("A2", 2)] {
        let rect = bounds(&long, label);
        let position = Offset::new(
            rect.origin.x + rect.size.width / 2.,
            rect.origin.y + rect.size.height / 2.,
        );
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = long.handle_input(InputEvent::Pointer { phase, position });
        }
        assert_eq!(hits.get() & bit, bit, "{label} must stay clickable");
    }
    assert_eq!(hits.get(), 3);
}

#[test]
fn leading_width_constrains_explicit_leading_content() {
    // The configured width sizes the leading slot even when explicit
    // content exists: content fills the slot, and the title starts one
    // slot plus the default gap later.
    for (width, lead_w, title_x) in [(24., 24., 40.), (56., 56., 72.)] {
        let runtime = mount_bar(
            AppBar::new(marker("Title", Size::new(40., 20.)))
                .toolbar_height(40.)
                .leading(marker("Lead", Size::new(10., 20.)))
                .leading_width(width),
        );
        let lead = bounds(&runtime, "Lead");
        assert_eq!(lead.origin.x, 0.);
        assert_eq!(
            lead.size.width, lead_w,
            "leading_width {width} must size the slot around explicit content"
        );
        assert_eq!(bounds(&runtime, "Title").origin.x, title_x);
    }
}

#[test]
fn centered_title_with_asymmetric_slots_uses_remaining_space() {
    // The 56px leading slot plus two 20px actions: the title cell spans
    // 56..160 (104px). The 72px padded content (16 gap + 40 title + 16 gap)
    // centers with a 16px offset, so the title starts at 56 + 16 + 16.
    // Flutter's `NavigationToolbar` centers on the whole toolbar instead,
    // (200 - 40) / 2 = 80, which needs the actions' measured width before
    // the title is placed.
    let runtime = mount_bar(
        AppBar::new(marker("Title", Size::new(40., 20.)))
            .toolbar_height(40.)
            .leading(marker("Lead", Size::new(10., 20.)))
            .actions([
                marker("A1", Size::new(20., 20.)),
                marker("A2", Size::new(20., 20.)),
            ])
            .center_title(true),
    );
    let title = bounds(&runtime, "Title");
    assert_eq!(title.origin.x, 88.);
    // Centered within the title cell, not the full toolbar.
    assert_eq!(title.origin.x + title.size.width / 2., 56. + 104. / 2.);
    // Side slots keep their reserved geometry.
    assert_eq!(bounds(&runtime, "Lead").origin.x, 0.);
    assert_eq!(bounds(&runtime, "A1").origin.x, 160.);
    assert_eq!(bounds(&runtime, "A2").origin.x, 180.);
}

#[test]
fn centered_title_clamps_to_remaining_space_under_pressure() {
    // A 130px title would need 162px of padded content in a 104px cell, so
    // it is constrained to the cell minus the symmetric gaps (72px) and
    // stays centered: 56 + 0 + 16 with both side slots exactly where they
    // belong. Nothing is dropped and no slot moves.
    let runtime = mount_bar(
        AppBar::new(marker("Title", Size::new(130., 20.)))
            .toolbar_height(40.)
            .leading(marker("Lead", Size::new(10., 20.)))
            .actions([
                marker("A1", Size::new(20., 20.)),
                marker("A2", Size::new(20., 20.)),
            ])
            .center_title(true),
    );
    let title = bounds(&runtime, "Title");
    assert_eq!(title.origin.x, 72.);
    assert_eq!(title.size.width, 72.);
    assert_eq!(title.origin.x + title.size.width / 2., 56. + 104. / 2.);
    assert_eq!(bounds(&runtime, "Lead").origin.x, 0.);
    assert_eq!(bounds(&runtime, "A1").origin.x, 160.);
    assert_eq!(bounds(&runtime, "A2").origin.x, 180.);
}

#[test]
fn flexible_space_paints_behind_toolbar_row() {
    use incular_rendering::PaintCommand;

    let flex = Color::rgba(1, 2, 3, 255);
    let toolbar = Color::rgba(4, 5, 6, 255);
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            AppBar::new(marker("Title", Size::new(40., 20.)))
                .toolbar_height(40.)
                .flexible_space(Widget::box_(Size::new(160., 40.), flex))
                .background_color(toolbar),
        )
        .into(),
    )
    .expect("mount");
    runtime
        .run_frame(Constraints::tight(Size::new(200., 40.)))
        .expect("frame");
    let commands = runtime.tree_mut().paint().expanded();
    let commands = commands.commands();
    let flex_at = commands.iter().position(|command| {
        matches!(command, PaintCommand::Rect { rect, color }
            if *color == flex && rect.size == Size::new(160., 40.))
    });
    let title_at = commands.iter().position(|command| {
        matches!(command, PaintCommand::Rect { rect, color }
            if *color == Color::WHITE && rect.size == Size::new(40., 20.))
    });
    let (flex_at, title_at) = (flex_at.expect("flex paint"), title_at.expect("title paint"));
    assert!(
        flex_at < title_at,
        "flexible space must paint beneath the toolbar row"
    );
    assert!(
        commands.iter().any(|command| {
            matches!(command, PaintCommand::RRect { brush, .. }
            if *brush == incular_rendering::Brush::Solid(toolbar))
        }),
        "toolbar background must still paint with flexible space set"
    );
}

#[test]
fn elevation_paints_shadow_only_when_positive() {
    use incular_rendering::PaintCommand;

    for (elevation, shadowed) in [(0., false), (4., true)] {
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                AppBar::new(marker("Title", Size::new(40., 20.)))
                    .toolbar_height(40.)
                    .elevation(elevation),
            )
            .into(),
        )
        .expect("mount");
        runtime
            .run_frame(Constraints::tight(Size::new(200., 40.)))
            .expect("frame");
        let paint = runtime.tree_mut().paint();
        let has_shadow = paint.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::PushDropShadow { .. })
                || format!("{command:?}").contains("DropShadow")
        });
        assert_eq!(
            has_shadow, shadowed,
            "elevation {elevation} must control shadow paint"
        );
    }
}

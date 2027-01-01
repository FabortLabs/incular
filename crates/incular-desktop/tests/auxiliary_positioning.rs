//! Native auxiliary window placement from a `WindowPositioner`.

use incular_core::{Offset, Rect, Size};
use incular_desktop::{
    AuxiliaryWindowGeometry, NativePlacement, centered_origin, plan_auxiliary_window,
    satellite_offset, satellite_origin,
};
use incular_platform::{PhysicalScreenPosition, PhysicalScreenRect, PhysicalSize, WindowPlacement};
use incular_widgets::{
    WindowPositioner, WindowPositionerAnchor as Anchor,
    WindowPositionerConstraintAdjustment as Adjust,
};

fn plan(adjustment: Adjust, scale: f64) -> Option<NativePlacement> {
    plan_auxiliary_window(
        WindowPlacement::at(
            Rect::from_origin_size(Offset::new(180., 130.), Size::new(10., 10.)),
            WindowPositioner::default()
                .parent_anchor(Anchor::BottomRight)
                .child_anchor(Anchor::TopLeft)
                .constraint_adjustment(adjustment),
        ),
        AuxiliaryWindowGeometry {
            owner_origin: PhysicalScreenPosition::new(-500, 100),
            owner_inner: PhysicalSize::new(400, 300),
            owner_frame: PhysicalScreenRect::new(-510, 70, 420, 340),
            owner_scale: scale,
            child_outer: PhysicalSize::new(120, 80),
            child_inner: PhysicalSize::new(100, 60),
            work_area: PhysicalScreenRect::new(-540, 50, 480, 360),
        },
    )
}

#[test]
fn auxiliary_positioning_uses_owner_dpi_and_screen_origin_before_flips() {
    assert_eq!(
        plan(
            Adjust {
                flip_x: true,
                flip_y: true,
                ..Adjust::default()
            },
            2.
        ),
        Some(NativePlacement {
            origin: PhysicalScreenPosition::new(-260, 280),
            inner_size: PhysicalSize::new(100, 60),
        })
    );
    assert_eq!(plan(Adjust::default(), f64::NAN), None);
}

#[test]
fn auxiliary_positioning_resizes_outer_frame_without_counting_decorations_as_content() {
    assert_eq!(
        plan(
            Adjust {
                resize_x: true,
                resize_y: true,
                ..Adjust::default()
            },
            2.
        ),
        Some(NativePlacement {
            origin: PhysicalScreenPosition::new(-120, 380),
            inner_size: PhysicalSize::new(40, 10),
        })
    );
}

#[test]
fn placement_without_an_anchor_uses_the_owners_whole_frame_and_scales_the_offset() {
    let placed = plan_auxiliary_window(
        WindowPlacement::beside_parent(
            WindowPositioner::default()
                .parent_anchor(Anchor::TopLeft)
                .child_anchor(Anchor::TopLeft)
                .offset(Offset::new(6., 4.)),
        ),
        AuxiliaryWindowGeometry {
            owner_origin: PhysicalScreenPosition::new(110, 130),
            owner_inner: PhysicalSize::new(400, 300),
            owner_frame: PhysicalScreenRect::new(100, 100, 420, 340),
            owner_scale: 1.5,
            child_outer: PhysicalSize::new(120, 80),
            child_inner: PhysicalSize::new(100, 60),
            work_area: PhysicalScreenRect::new(0, 0, 1920, 1040),
        },
    );
    assert_eq!(
        placed.map(|placed| placed.origin),
        Some(PhysicalScreenPosition::new(109, 106))
    );
}

#[test]
fn a_window_at_a_point_may_leave_its_parent_but_not_the_display() {
    let origin = |point: Offset| {
        let geometry = AuxiliaryWindowGeometry {
            owner_origin: PhysicalScreenPosition::new(110, 130),
            owner_inner: PhysicalSize::new(400, 300),
            owner_frame: PhysicalScreenRect::new(100, 100, 420, 340),
            owner_scale: 2.,
            child_outer: PhysicalSize::new(120, 80),
            child_inner: PhysicalSize::new(100, 60),
            work_area: PhysicalScreenRect::new(0, 0, 1920, 1040),
        };
        plan_auxiliary_window(WindowPlacement::at_point(point), geometry)
            .map(|placed| (placed.origin.x, placed.origin.y))
    };
    assert_eq!(origin(Offset::new(500., 40.)), Some((1110, 210)));
    assert_eq!(origin(Offset::new(-30., -20.)), Some((50, 90)));
    assert_eq!(origin(Offset::new(5000., 40.)), Some((1800, 210)));
}

#[test]
fn a_satellite_keeps_its_logical_offset_across_scales() {
    let parent = PhysicalScreenPosition::new(100, 100);
    let offset =
        satellite_offset(parent, PhysicalScreenPosition::new(40, 160), 1.5).expect("a real scale");
    assert_eq!(offset, Offset::new(-40., 40.));
    assert_eq!(
        satellite_origin(PhysicalScreenPosition::new(1000, 0), offset, 2.),
        Some(PhysicalScreenPosition::new(920, 80))
    );
    assert_eq!(satellite_offset(parent, parent, 0.), None);
}

#[test]
fn a_dialog_centers_on_its_parents_frame() {
    assert_eq!(
        centered_origin(
            PhysicalScreenRect::new(-200, 50, 800, 600),
            PhysicalSize::new(400, 200)
        ),
        PhysicalScreenPosition::new(0, 250)
    );
    // One larger than its parent overhangs it evenly.
    assert_eq!(
        centered_origin(
            PhysicalScreenRect::new(100, 100, 100, 100),
            PhysicalSize::new(300, 100)
        ),
        PhysicalScreenPosition::new(0, 100)
    );
}

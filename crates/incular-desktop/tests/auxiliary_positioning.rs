//! Native auxiliary window placement from a `WindowPositioner`.

use incular_core::{Offset, Rect, Size};
use incular_desktop::{AuxiliaryWindowGeometry, NativePlacement, plan_auxiliary_window};
use incular_platform::{PhysicalScreenPosition, PhysicalScreenRect, PhysicalSize, WindowId};
use incular_runtime::NativeAuxiliaryPlacement;
use incular_widgets::{
    WindowPositioner, WindowPositionerAnchor as Anchor,
    WindowPositionerConstraintAdjustment as Adjust,
};

fn plan(adjustment: Adjust, scale: f64) -> Option<NativePlacement> {
    plan_auxiliary_window(
        NativeAuxiliaryPlacement {
            owner: WindowId::from_parts(0, 34),
            anchor: Rect::from_origin_size(Offset::new(180., 130.), Size::new(10., 10.)),
            positioner: WindowPositioner::default()
                .parent_anchor(Anchor::BottomRight)
                .child_anchor(Anchor::TopLeft)
                .constraint_adjustment(adjustment),
        },
        AuxiliaryWindowGeometry {
            owner_origin: PhysicalScreenPosition::new(-500, 100),
            owner_inner: PhysicalSize::new(400, 300),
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

//! Native boundary for opt-in ViewAnchor positioning.

use super::DesktopHost;
use incular_core::{Offset, Rect, Size};
use incular_platform::{
    CapabilitySupport, NativeWindowSystem, PhysicalScreenPosition, PhysicalScreenRect,
    PhysicalSize, WindowId,
};
use incular_runtime::NativeAuxiliaryPlacement;
use winit::{dpi::PhysicalPosition, window::Window};

#[derive(Debug, PartialEq, Eq)]
struct NativePlacement {
    origin: PhysicalScreenPosition,
    inner_size: PhysicalSize,
}

fn plan_auxiliary_window(
    placement: NativeAuxiliaryPlacement,
    owner_origin: PhysicalScreenPosition,
    owner_inner: PhysicalSize,
    owner_scale: f64,
    child_outer: PhysicalSize,
    child_inner: PhysicalSize,
    work_area: PhysicalScreenRect,
) -> Option<NativePlacement> {
    if !owner_scale.is_finite()
        || owner_scale <= 0.
        || owner_inner.is_zero()
        || child_outer.is_zero()
        || child_inner.is_zero()
        || work_area.size.is_zero()
    {
        return None;
    }
    let parent = Rect::from_origin_size(
        Offset::new(owner_origin.x as f32, owner_origin.y as f32),
        Size::new(owner_inner.width as f32, owner_inner.height as f32),
    );
    let anchor = Rect::from_origin_size(
        Offset::new(
            (f64::from(owner_origin.x) + f64::from(placement.anchor.origin.x) * owner_scale) as f32,
            (f64::from(owner_origin.y) + f64::from(placement.anchor.origin.y) * owner_scale) as f32,
        ),
        Size::maybe_new(
            (f64::from(placement.anchor.size.width) * owner_scale) as f32,
            (f64::from(placement.anchor.size.height) * owner_scale) as f32,
        )?,
    );
    let output = Rect::from_origin_size(
        Offset::new(work_area.origin.x as f32, work_area.origin.y as f32),
        Size::new(work_area.size.width as f32, work_area.size.height as f32),
    );
    let frame = placement.positioner.try_place_window(
        Size::new(child_outer.width as f32, child_outer.height as f32),
        anchor,
        parent,
        output,
    )?;
    let coordinate = |value| {
        let value = f64::from(value).round();
        (value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX)).then_some(value as i32)
    };
    let inner = |extent: f32, outer: u32, inner: u32| {
        let target = f64::from(extent).round() as u32;
        if target == outer {
            return inner;
        }
        // Some native hosts cannot report decorations until first show.
        // Do not shrink the client using inconsistent decoration metrics.
        let Some(decoration) = outer.checked_sub(inner) else {
            return inner;
        };
        target.saturating_sub(decoration).max(1)
    };
    Some(NativePlacement {
        origin: PhysicalScreenPosition::new(
            coordinate(frame.origin.x)?,
            coordinate(frame.origin.y)?,
        ),
        inner_size: PhysicalSize::new(
            inner(frame.size.width, child_outer.width, child_inner.width),
            inner(frame.size.height, child_outer.height, child_inner.height),
        ),
    })
}

impl DesktopHost {
    /// The owner coordinates and output come from the actual native window.
    /// Do not fabricate a screen origin on hosts such as Wayland.
    pub(super) fn place_native_auxiliary(
        &self,
        id: WindowId,
        child: &Window,
    ) -> Option<PhysicalSize> {
        let placement = self.application.native_auxiliary_placement(id)?;
        if self.window_system == Some(NativeWindowSystem::Wayland)
            || self
                .application
                .window_capabilities(placement.owner)?
                .display
                .set_window_position
                != CapabilitySupport::Supported
        {
            return None;
        }
        let owner_native = self.native_ids.get(&placement.owner)?;
        let owner = &self.windows.get(owner_native)?.window;
        let native_origin = owner.inner_position().ok()?;
        let monitor = owner.current_monitor()?;
        let monitor_origin = monitor.position();
        let monitor_size = monitor.size();
        let work_area = self
            .platform_services
            .work_area(&monitor)
            .unwrap_or_else(|| {
                PhysicalScreenRect::new(
                    monitor_origin.x,
                    monitor_origin.y,
                    monitor_size.width,
                    monitor_size.height,
                )
            });
        let owner_inner = owner.inner_size();
        let child_outer = child.outer_size();
        let child_inner = child.inner_size();
        let target = plan_auxiliary_window(
            placement,
            PhysicalScreenPosition::new(native_origin.x, native_origin.y),
            PhysicalSize::new(owner_inner.width, owner_inner.height),
            owner.scale_factor(),
            PhysicalSize::new(child_outer.width, child_outer.height),
            PhysicalSize::new(child_inner.width, child_inner.height),
            work_area,
        )?;
        let origin = PhysicalPosition::new(target.origin.x, target.origin.y);
        if child.outer_position().ok() != Some(origin) {
            child.set_outer_position(origin);
        }
        if (target.inner_size.width, target.inner_size.height)
            == (child_inner.width, child_inner.height)
        {
            return None;
        }
        child
            .request_inner_size(winit::dpi::PhysicalSize::new(
                target.inner_size.width,
                target.inner_size.height,
            ))
            .map(|size| PhysicalSize::new(size.width, size.height))
    }

    pub(super) fn reposition_native_auxiliary(&mut self, id: WindowId) {
        if self.application.native_auxiliary_placement(id).is_none() {
            return;
        }
        let Some(window) = self
            .native_ids
            .get(&id)
            .and_then(|native| self.windows.get(native))
            .map(|state| state.window.clone())
        else {
            return;
        };
        if let Some(size) = self.place_native_auxiliary(id, &window) {
            self.resize_window(id, size, window.scale_factor());
        }
    }

    pub(super) fn reposition_native_auxiliary_children(&mut self, owner: WindowId) {
        for id in self.application.auxiliary_window_ids(owner) {
            self.reposition_native_auxiliary(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            PhysicalScreenPosition::new(-500, 100),
            PhysicalSize::new(400, 300),
            scale,
            PhysicalSize::new(120, 80),
            PhysicalSize::new(100, 60),
            PhysicalScreenRect::new(-540, 50, 480, 360),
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
}

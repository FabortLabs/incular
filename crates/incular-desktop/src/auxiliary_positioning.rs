//! Places a window against its parent with Flutter's positioner rules.

use super::DesktopHost;
use crate::owned_windows::{client_origin, frame, satellite_origin};
use incular_core::{Offset, Rect, Size};
use incular_platform::{
    CapabilitySupport, NativeWindowSystem, PhysicalScreenPosition, PhysicalScreenRect,
    PhysicalSize, WindowId, WindowKind, WindowPlacement,
};
use winit::{dpi::PhysicalPosition, window::Window};

/// Where a native auxiliary window goes: its outer origin on screen and
/// the client size to request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativePlacement {
    /// The outer frame's top-left corner in physical screen pixels.
    pub origin: PhysicalScreenPosition,
    /// The client size, excluding the decorations the host reported.
    pub inner_size: PhysicalSize,
}

/// The native measurements an auxiliary window is placed against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuxiliaryWindowGeometry {
    /// The owner's client origin in physical screen pixels.
    pub owner_origin: PhysicalScreenPosition,
    /// The owner's client size in physical pixels.
    pub owner_inner: PhysicalSize,
    /// The owner's outer frame, which a placement without an anchor uses.
    pub owner_frame: PhysicalScreenRect,
    /// The owner's device pixel ratio; anchors are in its logical pixels.
    pub owner_scale: f64,
    /// The auxiliary window's outer frame size, including decorations.
    pub child_outer: PhysicalSize,
    /// The auxiliary window's client size.
    pub child_inner: PhysicalSize,
    /// The usable area of the monitor the window goes on.
    pub work_area: PhysicalScreenRect,
}

/// Places an auxiliary window with Flutter's `WindowPositioner` rules,
/// scaling the logical anchor by the owner's DPI and constraining the
/// outer frame to the work area. Returns `None` for degenerate geometry or
/// a placement outside the host's coordinate range.
#[must_use]
pub fn plan_auxiliary_window(
    placement: WindowPlacement,
    geometry: AuxiliaryWindowGeometry,
) -> Option<NativePlacement> {
    let AuxiliaryWindowGeometry {
        owner_origin,
        owner_inner,
        owner_frame,
        owner_scale,
        child_outer,
        child_inner,
        work_area,
    } = geometry;
    if !owner_scale.is_finite()
        || owner_scale <= 0.
        || owner_inner.is_zero()
        || child_outer.is_zero()
        || child_inner.is_zero()
        || work_area.size.is_zero()
    {
        return None;
    }
    let (parent, anchor) = match placement.anchor {
        Some(anchor) => {
            let origin = |screen: i32, anchor: f32| {
                (f64::from(screen) + f64::from(anchor) * owner_scale) as f32
            };
            let extent = |anchor: f32| (f64::from(anchor) * owner_scale) as f32;
            let anchor = Rect::from_origin_size(
                Offset::new(
                    origin(owner_origin.x, anchor.origin.x),
                    origin(owner_origin.y, anchor.origin.y),
                ),
                Size::maybe_new(extent(anchor.size.width), extent(anchor.size.height))?,
            );
            let client = PhysicalScreenRect {
                origin: owner_origin,
                size: owner_inner,
            };
            (rect(client), anchor)
        }
        None => (rect(owner_frame), rect(owner_frame)),
    };
    // Attaching to the anchor itself keeps the point where it is.
    let parent = if placement.detached { anchor } else { parent };
    let output = rect(work_area);
    let mut positioner = placement.positioner;
    positioner.offset = Offset::new(
        positioner.offset.x * owner_scale as f32,
        positioner.offset.y * owner_scale as f32,
    );
    let frame = positioner.try_place_window(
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

fn rect(screen: PhysicalScreenRect) -> Rect {
    Rect::from_origin_size(
        Offset::new(screen.origin.x as f32, screen.origin.y as f32),
        Size::new(screen.size.width as f32, screen.size.height as f32),
    )
}

impl DesktopHost {
    /// The owner coordinates and output come from the actual native window.
    /// Do not fabricate a screen origin on hosts such as Wayland.
    pub(super) fn place_native_auxiliary(
        &self,
        id: WindowId,
        child: &Window,
    ) -> Option<PhysicalSize> {
        let (owner_id, placement) = self.application.window_placement(id)?;
        if self.window_system == Some(NativeWindowSystem::Wayland)
            || self
                .application
                .window_capabilities(owner_id)?
                .display
                .set_window_position
                != CapabilitySupport::Supported
        {
            return None;
        }
        let owner_native = self.native_ids.get(&owner_id)?;
        let owner = &self.windows.get(owner_native)?.window;
        if owner.is_minimized().unwrap_or(false) {
            return None;
        }
        let owner_origin = client_origin(owner)?;
        let detached = placement
            .anchor
            .filter(|_| placement.detached)
            .and_then(|anchor| satellite_origin(owner_origin, anchor.origin, owner.scale_factor()))
            .and_then(|point| {
                owner.available_monitors().find(|monitor| {
                    let (origin, size) = (monitor.position(), monitor.size());
                    let within = |point: i32, origin: i32, extent: u32| {
                        (0..i64::from(extent)).contains(&(i64::from(point) - i64::from(origin)))
                    };
                    within(point.x, origin.x, size.width) && within(point.y, origin.y, size.height)
                })
            });
        let monitor = detached.or_else(|| owner.current_monitor())?;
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
            AuxiliaryWindowGeometry {
                owner_origin,
                owner_inner: PhysicalSize::new(owner_inner.width, owner_inner.height),
                owner_frame: frame(owner)?,
                owner_scale: owner.scale_factor(),
                child_outer: PhysicalSize::new(child_outer.width, child_outer.height),
                child_inner: PhysicalSize::new(child_inner.width, child_inner.height),
                work_area,
            },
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
        // A satellite's placement says where it opens. From then on it keeps
        // the place its user gives it.
        if self.application.window_placement(id).is_none()
            || self.application.window_kind(id) == Some(WindowKind::Satellite)
        {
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
        // X11 does not report the moves of a window without a window manager.
        self.publish_window_state(id);
    }

    pub(super) fn reposition_native_auxiliary_children(&mut self, owner: WindowId) {
        self.settle_satellites(owner);
        for id in self.application.auxiliary_window_ids(owner) {
            self.reposition_native_auxiliary(id);
        }
    }
}

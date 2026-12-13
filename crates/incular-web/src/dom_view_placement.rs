//! Browser-space geometry for a canvas embedded in an ordinary page.

use incular_core::{Offset, Rect, Size};
use web_sys::HtmlCanvasElement;

pub(crate) struct CanvasGeometry {
    origin: Offset,
    clip: Option<Rect>,
}

impl CanvasGeometry {
    pub(crate) fn measure(canvas: &HtmlCanvasElement) -> Self {
        let rect = canvas.get_bounding_client_rect();
        let origin = Offset::new(rect.x() as f32, rect.y() as f32);
        let mut clip = [rect.left(), rect.top(), rect.right(), rect.bottom()];
        let Some(window) = web_sys::window().filter(|_| canvas.is_connected()) else {
            return Self { origin, clip: None };
        };
        // The DOM slot is fixed to the browser viewport, not to the
        // application canvas. Reapply the browser's clipping on that route.
        let width = window.inner_width().ok().and_then(|value| value.as_f64());
        let height = window.inner_height().ok().and_then(|value| value.as_f64());
        if let Some(width) = width {
            clip[0] = clip[0].max(0.);
            clip[2] = clip[2].min(width);
        }
        if let Some(height) = height {
            clip[1] = clip[1].max(0.);
            clip[3] = clip[3].min(height);
        }

        let mut ancestor = canvas.parent_element();
        while let Some(element) = ancestor {
            ancestor = element.parent_element();
            let Some(style) = window.get_computed_style(&element).ok().flatten() else {
                continue;
            };
            let clips = |axis| {
                style.get_property_value(axis).is_ok_and(|value| {
                    matches!(
                        value.as_str(),
                        "auto" | "scroll" | "hidden" | "clip" | "overlay"
                    )
                })
            };
            let clips_x = clips("overflow-x");
            let clips_y = clips("overflow-y");
            if !clips_x && !clips_y {
                continue;
            }
            let bounds = element.get_bounding_client_rect();
            // clientLeft/Top exclude the border and include an RTL gutter
            // when it occupies the left edge of a scrolling element.
            if clips_x {
                let left = bounds.left() + f64::from(element.client_left());
                clip[0] = clip[0].max(left);
                clip[2] = clip[2].min(left + f64::from(element.client_width()));
            }
            if clips_y {
                let top = bounds.top() + f64::from(element.client_top());
                clip[1] = clip[1].max(top);
                clip[3] = clip[3].min(top + f64::from(element.client_height()));
            }
        }

        let [left, top, right, bottom] = clip;
        Self {
            origin,
            clip: (left < right && top < bottom).then(|| {
                Rect::from_origin_size(
                    Offset::new(left as f32, top as f32),
                    Size::new((right - left) as f32, (bottom - top) as f32),
                )
            }),
        }
    }

    pub(crate) fn project(&self, bounds: Rect, visible: Rect) -> Option<SlotLayout> {
        let visible = Rect::from_origin_size(visible.origin + self.origin, visible.size);
        let clip = visible.intersection(self.clip?)?;
        if clip.size.width <= 0. || clip.size.height <= 0. {
            return None;
        }
        let slot = Rect::from_origin_size(bounds.origin + self.origin - clip.origin, bounds.size);
        Some(SlotLayout { clip, slot })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SlotLayout {
    pub(crate) clip: Rect,
    pub(crate) slot: Rect,
}

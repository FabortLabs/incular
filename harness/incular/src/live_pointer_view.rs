//! Opt-in pointer indicators for live parity test views.

use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size, Transform, time::Instant};
use incular_rendering::{Canvas, CornerRadii, DisplayList, Path, Stroke};
use incular_runtime::{EventTarget, Runtime};
use incular_widgets::internal::TreeError;

struct Contact {
    id: u64,
    position: Offset,
    // 0 while held; 2, then 1 for the two release paint passes.
    release_frames: u8,
}

pub struct LivePointerView {
    runtime: Runtime,
    size: Size,
    contacts: Vec<Contact>,
}

impl LivePointerView {
    /// Wraps one widget-testing Runtime, never the device-event path.
    pub fn new(runtime: Runtime, size: Size) -> Self {
        Self {
            runtime,
            size,
            contacts: Vec::new(),
        }
    }

    pub fn set_surface_size(&mut self, size: Size) {
        if self.size != size {
            self.size = size;
            self.runtime.request_frame();
        }
    }

    /// Dispatches the actual test input to the widget tree. The indicator
    /// records the view position even when the event does not hit a widget.
    pub fn input_at(&mut self, event: InputEvent, now: Instant) -> Option<EventTarget> {
        let contact = match &event {
            InputEvent::Pointer { phase, position } => Some((0, *phase, *position)),
            InputEvent::PointerWithId {
                pointer,
                phase,
                position,
            }
            | InputEvent::PointerWithMetadata {
                pointer,
                phase,
                position,
                ..
            } => Some((*pointer, *phase, *position)),
            _ => None,
        };
        if let Some((id, phase, position)) = contact
            && position.x.is_finite()
            && position.y.is_finite()
        {
            let existing = self.contacts.iter_mut().find(|entry| entry.id == id);
            let changed = match (phase, existing) {
                (PointerPhase::Down, Some(entry)) => {
                    entry.position = position;
                    entry.release_frames = 0;
                    true
                }
                (PointerPhase::Down, None) => {
                    self.contacts.push(Contact {
                        id,
                        position,
                        release_frames: 0,
                    });
                    true
                }
                (PointerPhase::Move, Some(entry)) if entry.release_frames == 0 => {
                    entry.position = position;
                    true
                }
                (PointerPhase::Up | PointerPhase::Cancel, Some(entry)) => {
                    entry.position = position;
                    entry.release_frames = 2;
                    true
                }
                _ => false,
            };
            if changed {
                self.runtime.request_frame();
            }
        }
        self.runtime.handle_input_at(event, now)
    }

    #[must_use]
    pub fn frame_requested(&self) -> bool {
        self.runtime.frame_requested()
    }

    /// Paints the real widget scene followed by the live tester's overlay.
    pub fn frame_at(&mut self, now: Instant) -> Result<DisplayList, TreeError> {
        let (mut display, _) = self
            .runtime
            .run_frame_at(Constraints::tight(self.size), now)?;
        let radius = self.size.width.min(self.size.height) * 0.05;
        if self.contacts.is_empty() || !radius.is_finite() || radius <= 0. {
            return Ok(display);
        }
        let path = crosshair(radius);
        let stroke = Stroke {
            width: radius / 10.,
            ..Stroke::default()
        };
        let mut canvas = Canvas::default();
        let mut repaint = false;
        self.contacts.retain_mut(|entry| {
            let alpha = if entry.release_frames == 0 {
                255
            } else {
                entry.release_frames * 85
            };
            let outline = path.transformed(Transform::translation(entry.position));
            canvas.stroke_path(Arc::new(outline), color(entry.id, alpha), stroke);
            if entry.release_frames > 0 {
                entry.release_frames -= 1;
                repaint = true;
                entry.release_frames != 0
            } else {
                true
            }
        });
        display.extend_from(&canvas.finish());
        if repaint {
            self.runtime.request_frame();
        }
        Ok(display)
    }
}

fn crosshair(radius: f32) -> Path {
    let bounds = Rect::from_origin_size(
        Offset::new(-radius, -radius),
        Size::new(2. * radius, 2. * radius),
    );
    let mut outline = Path::builder();
    outline
        .rounded_rect(bounds, CornerRadii::uniform(radius))
        .move_to(Offset::new(0., -2. * radius))
        .line_to(Offset::new(0., 2. * radius))
        .move_to(Offset::new(-2. * radius, 0.))
        .line_to(Offset::new(2. * radius, 0.));
    outline.build()
}

fn color(pointer: u64, alpha: u8) -> Color {
    let hue = ((pointer % 360) * 35 % 360) as f64 / 60.;
    let partial = (255. * (1. - (hue % 2. - 1.).abs())).round() as u8;
    let [red, green, blue] = match hue as u32 {
        0 => [255, partial, 0],
        1 => [partial, 255, 0],
        2 => [0, 255, partial],
        3 => [0, partial, 255],
        4 => [partial, 0, 255],
        _ => [255, 0, partial],
    };
    Color::rgba(red, green, blue, alpha)
}

// Slots: retained layers moved or faded by this table instead of a new
// recording (`incular_rendering::SlotTable`). Every slot `s` has four
// entries at `4 * s`:
//   0: device offset (xy) and opacity factor minus one (z) to apply now,
//      and the motion mode (w): 0 holds still, 1 animates;
//   1: the animation's end values, laid out like entry 0, and its curve
//      (w): 0 linear, 1 cubic Bézier;
//   2: start time and duration in seconds, relative to `frame_time`;
//   3: the cubic's control points x1, y1, x2, y2.
// Slot zero is the scene outside every slot: all zero, so an all-zero
// table changes nothing. Its entry 1 carries the frame time instead.
// The declaration of `slot_table` is prepended per target.

struct SlotMotion {
  offset: vec2<f32>,
  opacity: f32,
}

fn slot_frame_time() -> f32 {
  return slot_table[1].x;
}

// Flutter's `Cubic.transform`: bisect x(t) to 1e-3, then evaluate y(t).
fn slot_cubic(x: f32, control: vec4<f32>) -> f32 {
  var low = 0.;
  var high = 1.;
  var t = x;
  for (var i = 0; i < 24; i += 1) {
    t = 0.5 * (low + high);
    let u = 1. - t;
    let estimate = 3. * control.x * u * u * t + 3. * control.z * u * t * t + t * t * t;
    if (abs(x - estimate) < 0.001) {
      break;
    }
    if (estimate < x) {
      low = t;
    } else {
      high = t;
    }
  }
  let u = 1. - t;
  return 3. * control.y * u * u * t + 3. * control.w * u * t * t + t * t * t;
}

fn slot_motion(slot: u32) -> SlotMotion {
  let base = slot * 4u;
  let still = slot_table[base];
  var now = still.xyz;
  if (still.w == 1.) {
    let end = slot_table[base + 1u];
    let timing = slot_table[base + 2u];
    let elapsed = slot_frame_time() - timing.x;
    var progress = 1.;
    if (timing.y > 0.) {
      progress = clamp(elapsed / timing.y, 0., 1.);
    }
    if (end.w == 1. && progress > 0. && progress < 1.) {
      progress = slot_cubic(progress, slot_table[base + 3u]);
    }
    now = mix(still.xyz, end.xyz, progress);
  }
  return SlotMotion(now.xy, 1. + now.z);
}

// Slots: retained layers moved or faded by this table instead of a new
// recording (`incular_rendering::SlotTable`). Every slot `s` has four
// entries at `4 * s`:
//   0: device offset (xy) and opacity factor minus one (z) to apply now,
//      and the motion mode (w): 0 holds still, 1 animates;
//      2 supplies the absolute device matrix (xy = origin, entry 1 =
//      linear part, entry 0.z = rectangle coverage mode);
//      3/4 also animate the origin to entry 2.zw (linear/cubic).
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
  matrix: vec4<f32>,
  rectangle_mode: f32,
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
  let base = (slot & 65535u) * 4u;
  // Bit 16 is a CPU-side paint ordering barrier.
  let still = slot_read(base);
  if (still.w == 2.) {
    return SlotMotion(still.xy, 1., slot_read(base + 1u), still.z);
  }
  var now = still.xyz;
  if (still.w != 0.) {
    let end = slot_read(base + 1u);
    let timing = slot_read(base + 2u);
    let elapsed = slot_frame_time() - timing.x;
    // A zero-duration jump still waits for its scheduled start.
    var progress = step(0., elapsed);
    if (timing.y > 0.) {
      progress = clamp(elapsed / timing.y, 0., 1.);
    }
    if (((still.w == 1. && end.w == 1.) || still.w == 4.) && progress > 0. && progress < 1.) {
      progress = slot_cubic(progress, slot_read(base + 3u));
    }
    if (still.w >= 3.) {
      return SlotMotion(mix(still.xy, timing.zw, progress), 1., end, still.z);
    }
    now = mix(still.xyz, end.xyz, progress);
  }
  return SlotMotion(now.xy, 1. + now.z, vec4(0.), 0.);
}

// Absolute matrices are composed once per coordinate system, in f64 on
// the CPU. Other entries keep the translation-only animation fast path.
fn slot_axes(motion: SlotMotion, axes: vec4<f32>) -> vec4<f32> {
  return select(axes, motion.matrix, motion.rectangle_mode != 0.);
}

fn slot_origin(motion: SlotMotion, origin: vec2<f32>) -> vec2<f32> {
  return select(origin + motion.offset, motion.offset, motion.rectangle_mode != 0.);
}

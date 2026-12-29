//! One allocation for render objects with the same plain configuration.
//!
//! A page repeats a few paddings, constraints, alignments and backgrounds
//! many times over: of 6000 render objects of a gallery, 240 configurations
//! were different. Those made of plain values are compared with the last two
//! of the same hash, and share the allocation of the one they are equal to.
//! Two, because a list repeats its few configurations in turn: two of them
//! that met in a slot for one would replace each other on every row.

use crate::tree::RenderKind;
use incular_core::Color;
use incular_rendering::Brush;
use std::cell::RefCell;
use std::rc::Rc;

const SLOT_BITS: u32 = 6;

/// The last two configurations of one hash, the latest first.
type Slot = [Option<Rc<RenderKind>>; 2];

thread_local! {
    static RECENT: RefCell<[Slot; 1 << SLOT_BITS]> =
        const { RefCell::new([const { [const { None }; 2] }; 1 << SLOT_BITS]) };
}

/// `kind` as a render object keeps it.
pub(super) fn retained_kind(kind: RenderKind) -> Rc<RenderKind> {
    let Some(slot) = slot(&kind) else {
        return Rc::new(kind);
    };
    RECENT.with_borrow_mut(|recent| {
        let [latest, older] = &mut recent[slot];
        if let Some(known) = latest
            && **known == kind
        {
            return known.clone();
        }
        // Either the older one becomes the latest, or it makes room.
        std::mem::swap(latest, older);
        match latest {
            Some(known) if **known == kind => known.clone(),
            _ => latest.insert(Rc::new(kind)).clone(),
        }
    })
}

/// Where `kind` is looked for, or `None` when it is hardly ever repeated or
/// owns something that must not outlive its render object.
fn slot(kind: &RenderKind) -> Option<usize> {
    let hash = match kind {
        RenderKind::LayoutBuilder => mix(0, []),
        RenderKind::Constrained { constraints, .. } => mix(
            1,
            [
                constraints.min_width(),
                constraints.max_width(),
                constraints.min_height(),
                constraints.max_height(),
            ],
        ),
        RenderKind::Padding { padding } => mix(
            2,
            [padding.left, padding.top, padding.right, padding.bottom],
        ),
        RenderKind::Align {
            alignment,
            width_factor,
            ..
        } => mix(3, [alignment.x, alignment.y, width_factor.unwrap_or(-1.)]),
        RenderKind::Flex { flex, .. } => mix(
            4 + flex.direction as u32,
            [
                flex.spacing,
                f32::from(flex.main_axis_size as u8),
                f32::from(flex.cross_axis_alignment as u8),
            ],
        ),
        RenderKind::Flexible { flex, .. } => mix(6, [*flex as f32]),
        RenderKind::Stack { stack } => mix(7, [stack.alignment.x, stack.alignment.y]),
        RenderKind::Decorated {
            background, radius, ..
        } => {
            let color = match background {
                None => 0,
                Some(Brush::Solid(color)) => bits(*color),
                Some(_) => return None,
            };
            mix(8 ^ color.rotate_left(8), [radius.top_left])
        }
        RenderKind::Button {
            color, hover_color, ..
        } => mix(
            9 ^ bits(*color) ^ hover_color.map_or(0, bits).rotate_left(16),
            [],
        ),
        _ => return None,
    };
    Some((hash >> (u32::BITS - SLOT_BITS)) as usize)
}

fn bits(color: Color) -> u32 {
    u32::from_le_bytes([color.red, color.green, color.blue, color.alpha])
}

fn mix<const N: usize>(seed: u32, values: [f32; N]) -> u32 {
    let step = |hash: u32, bits: u32| (hash.rotate_left(5) ^ bits).wrapping_mul(0x9E37_79B9);
    values
        .iter()
        .fold(step(0, seed ^ 0x5555_5555), |hash, value| {
            step(hash, value.to_bits())
        })
}

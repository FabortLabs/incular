//! A two-level index over the paragraphs of an immutable document.
//! A small document owns its vector directly. In a long document whole
//! blocks survive an edit. Only their origins in the new version change.

use crate::TextLayout;
use std::sync::{Arc, OnceLock};

const EXACT_PIXELS: f32 = 16_777_216.;

/// One paragraph and its position, relative to a block in storage and
/// relative to the document when read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParagraphSlot<T = Arc<TextLayout>> {
    pub(crate) byte: usize,
    pub(crate) y: f32,
    pub(crate) first_line: usize,
    pub(crate) layout: T,
}

pub(crate) type ParagraphRef<'a> = ParagraphSlot<&'a Arc<TextLayout>>;

#[derive(Clone, Copy, Debug, Default)]
struct Origin {
    first: usize,
    byte: usize,
    first_line: usize,
    y: f32,
}

impl Origin {
    fn position(self, slot: &ParagraphSlot) -> ParagraphRef<'_> {
        ParagraphSlot {
            byte: self.byte + slot.byte,
            y: self.y + slot.y,
            first_line: self.first_line + slot.first_line,
            layout: &slot.layout,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    origin: Origin,
    slots: Arc<[ParagraphSlot]>,
    width: f32,
    baseline: f32,
    exact: bool,
    /// Asked for only by selections of the `Max` width. An edited document
    /// shares the blocks it did not change, with the answers they have.
    longest_selection_line: OnceLock<f32>,
}

impl Block {
    fn longest_selection_line(&self) -> f32 {
        *self
            .longest_selection_line
            .get_or_init(|| longest_selection_line(&self.slots))
    }

    fn can_shift(&self, top: f32) -> bool {
        // Snapped heights are normally whole pixels. Only regroup f32
        // additions when every intermediate position is exact.
        self.exact
            && f64::from(top) + f64::from(self.slots[self.slots.len() - 1].y)
                <= f64::from(EXACT_PIXELS)
    }
}

fn longest_selection_line(slots: &[ParagraphSlot]) -> f32 {
    slots
        .iter()
        .map(|slot| slot.layout.longest_selection_line())
        .fold(0., f32::max)
}

#[derive(Debug)]
pub(crate) enum Paragraphs {
    Flat(Vec<ParagraphSlot>),
    Blocks(Vec<Block>),
}

impl Paragraphs {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Flat(slots) => slots.len(),
            Self::Blocks(blocks) => {
                let last = &blocks[blocks.len() - 1];
                last.origin.first + last.slots.len()
            }
        }
    }

    pub(crate) fn width(&self) -> f32 {
        match self {
            Self::Flat(slots) => slots
                .iter()
                .map(|s| s.layout.metrics.size.width)
                .fold(0., f32::max),
            Self::Blocks(blocks) => blocks.iter().map(|b| b.width).fold(0., f32::max),
        }
    }

    pub(crate) fn longest_selection_line(&self) -> f32 {
        match self {
            Self::Flat(slots) => longest_selection_line(slots),
            Self::Blocks(blocks) => blocks
                .iter()
                .map(Block::longest_selection_line)
                .fold(0., f32::max),
        }
    }

    #[inline]
    fn page(&self, matches: impl Fn(&Block) -> bool) -> ParagraphIter<'_> {
        match self {
            Self::Flat(slots) => ParagraphIter { slots, blocks: &[] },
            Self::Blocks(blocks) => {
                let start = blocks.partition_point(matches).saturating_sub(1);
                ParagraphIter {
                    slots: &blocks[start].slots,
                    blocks: &blocks[start..],
                }
            }
        }
    }

    #[inline]
    pub(crate) fn at(&self, index: usize) -> ParagraphRef<'_> {
        let page = self.page(|b| b.origin.first <= index);
        let origin = page.origin();
        origin.position(&page.slots[index - origin.first])
    }

    #[inline]
    pub(crate) fn iter_from(&self, index: usize) -> ParagraphIter<'_> {
        let mut page = self.page(|b| b.origin.first <= index);
        page.slots = &page.slots[index - page.origin().first..];
        page
    }

    #[inline]
    pub(crate) fn at_line(&self, line: usize) -> ParagraphIter<'_> {
        let mut page = self.page(|b| b.origin.first_line <= line);
        let local = line - page.origin().first_line;
        // Every paragraph has at least one line, even an empty one.
        // Unwrapped paragraphs have consecutive line indices.
        let first = if page
            .slots
            .get(local)
            .is_some_and(|slot| slot.first_line == local)
        {
            local
        } else {
            page.slots.partition_point(|s| s.first_line <= local) - 1
        };
        page.slots = &page.slots[first..];
        page
    }

    #[inline]
    pub(crate) fn for_byte(&self, byte: usize) -> (usize, ParagraphRef<'_>) {
        let page = self.page(|b| b.origin.byte <= byte);
        let local = byte - page.origin().byte;
        let index = page.slots.partition_point(|s| s.byte <= local) - 1;
        (
            page.origin().first + index,
            page.origin().position(&page.slots[index]),
        )
    }

    pub(crate) fn last_above(&self, is_above: impl Fn(f32) -> bool) -> Option<ParagraphRef<'_>> {
        let page = self.page(|b| is_above(b.origin.y + b.baseline));
        let index = page
            .slots
            .partition_point(|s| {
                let baseline = s.layout.lines.first().map_or(0., |line| line.baseline);
                is_above(page.origin().y + s.y + baseline)
            })
            .checked_sub(1)?;
        Some(page.origin().position(&page.slots[index]))
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ParagraphIter<'a> {
    slots: &'a [ParagraphSlot],
    // Starts with the current block. Empty for a flat document.
    blocks: &'a [Block],
}

impl ParagraphIter<'_> {
    #[inline]
    fn origin(&self) -> Origin {
        self.blocks.first().map_or(Origin::default(), |b| b.origin)
    }
}

impl<'a> Iterator for ParagraphIter<'a> {
    type Item = ParagraphRef<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.slots.is_empty() {
            self.blocks = self.blocks.get(1..)?;
            self.slots = &self.blocks.first()?.slots;
        }
        let (slot, rest) = self.slots.split_first()?;
        self.slots = rest;
        Some(self.origin().position(slot))
    }
}

pub(crate) struct ParagraphBuilder {
    blocks: Vec<Block>,
    pending: Vec<ParagraphSlot>,
    len: usize,
    target: usize,
}

impl ParagraphBuilder {
    pub(crate) fn new(count: usize) -> Self {
        // An edit copies a directory entry per block and the slots
        // around the change. Balance those two costs as documents grow.
        // Blocks carried from earlier versions keep their original size.
        let target = count.isqrt().clamp(16, 256);
        let blocks = if count < 2 * target {
            Vec::new()
        } else {
            Vec::with_capacity(count.div_ceil(target))
        };
        Self {
            blocks,
            pending: Vec::with_capacity(count.min(2 * target)),
            len: 0,
            target,
        }
    }

    fn flush(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let slots = &mut self.pending[..count];
        let exact =
            slots[count - 1].y <= EXACT_PIXELS && slots.iter().all(|slot| slot.y.fract() == 0.);
        let origin = Origin {
            first: self.len,
            byte: slots[0].byte,
            first_line: slots[0].first_line,
            y: if exact { slots[0].y } else { 0. },
        };
        let baseline =
            slots[0].y - origin.y + slots[0].layout.lines.first().map_or(0., |l| l.baseline);
        let mut width = 0f32;
        for slot in slots {
            width = width.max(slot.layout.metrics.size.width);
            slot.byte -= origin.byte;
            slot.first_line -= origin.first_line;
            slot.y -= origin.y;
        }
        self.blocks.push(Block {
            origin,
            width,
            baseline,
            exact,
            longest_selection_line: OnceLock::new(),
            slots: self.pending.drain(..count).collect(),
        });
        self.len += count;
    }

    pub(crate) fn push(&mut self, slot: ParagraphSlot) {
        self.pending.push(slot);
        if self.pending.len() == 2 * self.target {
            // Keep enough to finish a block even if the next paragraph
            // starts a shared suffix.
            self.flush(self.target);
        }
    }

    pub(crate) fn prefix(&mut self, previous: &Paragraphs, count: usize) {
        match previous {
            Paragraphs::Flat(slots) => self.pending.extend_from_slice(&slots[..count]),
            Paragraphs::Blocks(blocks) => {
                for block in blocks {
                    if self.len + block.slots.len() > count {
                        let origin = block.origin;
                        for slot in &block.slots[..count - self.len] {
                            self.push(ParagraphSlot {
                                byte: origin.byte + slot.byte,
                                y: origin.y + slot.y,
                                first_line: origin.first_line + slot.first_line,
                                layout: slot.layout.clone(),
                            });
                        }
                        break;
                    }
                    self.len += block.slots.len();
                    self.blocks.push(block.clone());
                }
            }
        }
    }

    pub(crate) fn suffix(
        &mut self,
        previous: &Paragraphs,
        first: usize,
        byte: usize,
        y: f32,
        first_line: usize,
    ) {
        let anchor = previous.at(first);
        let integral = y.fract() == 0. && anchor.y.fract() == 0.;
        let rebase = |slot: ParagraphRef<'_>| ParagraphSlot {
            byte: slot.byte - anchor.byte + byte,
            y: slot.y - anchor.y + y,
            first_line: slot.first_line - anchor.first_line + first_line,
            layout: slot.layout.clone(),
        };
        let blocks = match previous {
            Paragraphs::Flat(slots) => {
                for slot in &slots[first..] {
                    self.push(rebase(Origin::default().position(slot)));
                }
                return;
            }
            Paragraphs::Blocks(blocks) => blocks,
        };
        let index = blocks.partition_point(|b| b.origin.first <= first) - 1;
        for block in &blocks[index..] {
            let origin = block.origin;
            let local = first.saturating_sub(origin.first);
            let top = origin.y - anchor.y + y;
            if local == 0
                && (self.pending.is_empty() || self.pending.len() >= self.target)
                && integral
                && block.can_shift(top)
            {
                self.flush(self.pending.len());
                self.blocks.push(Block {
                    origin: Origin {
                        first: self.len,
                        byte: origin.byte - anchor.byte + byte,
                        first_line: origin.first_line - anchor.first_line + first_line,
                        y: top,
                    },
                    ..block.clone()
                });
                self.len += block.slots.len();
            } else {
                for slot in &block.slots[local..] {
                    self.push(rebase(origin.position(slot)));
                }
            }
        }
    }

    pub(crate) fn finish(mut self) -> Paragraphs {
        if self.blocks.is_empty() {
            Paragraphs::Flat(self.pending)
        } else {
            self.flush(self.pending.len());
            Paragraphs::Blocks(self.blocks)
        }
    }
}

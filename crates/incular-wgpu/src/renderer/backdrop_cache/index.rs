//! Bounded frame-local broad phase for ordered backdrop signatures. Index
//! individual static hard rectangles, not just their (often huge) batch;
//! all other contributions remain conservative, ordered whole batches.
use super::*;

const MIN_READERS: usize = 8;
const MIN_RECORDS: usize = 256;
const MIN_PREFIX_WORK: usize = 4096;
const MAX_AXIS_CELLS: u32 = 64;
const MIN_CELL_PIXELS: u32 = 64;
const MAX_CELLS_PER_RECT: usize = 16;
const MAX_REFERENCES: usize = 262_144;
const WHOLE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Contributor {
    pub(super) batch: u32,
    rect: u32,
}
impl Contributor {
    pub(super) const fn whole(self) -> bool {
        self.rect == WHOLE
    }
    pub(super) const fn instance(self) -> usize {
        self.rect as usize
    }
}

pub(super) struct SourceIndex {
    cols: u32,
    rows: u32,
    cell_x: u32,
    cell_y: u32,
    grid: Vec<Vec<Contributor>>,
    global: Vec<Contributor>,
    prefix: Vec<usize>,
}

impl SourceIndex {
    pub(super) fn build(
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        readers: usize,
    ) -> Option<Self> {
        if readers < MIN_READERS
            || width == 0
            || height == 0
            || !scale.is_finite()
            || scale <= 0.
            || batches.len() > MAX_REFERENCES
        {
            return None;
        }
        let count = batches
            .iter()
            .map(record_count)
            .fold(0usize, usize::saturating_add);
        if !(MIN_RECORDS..=MAX_REFERENCES).contains(&count)
            || count.saturating_mul(readers) < MIN_PREFIX_WORK
        {
            return None;
        }
        // Exactly coincident in-target rectangles have the same cell set
        // (or are all global). Other inputs are global too, so the largest
        // bucket would contain every record. Reject that dense control
        // before allocating a grid; sparse scenes stop at the first mismatch.
        let mut rectangles = batches.iter().filter_map(static_rectangles).flatten();
        let first = rectangles.next()?.rect;
        let bounds = [
            first.origin.x * scale,
            first.origin.y * scale,
            (first.origin.x + first.size.width) * scale,
            (first.origin.y + first.size.height) * scale,
        ];
        if bounds.iter().all(|v| v.is_finite())
            && bounds[0] <= bounds[2]
            && bounds[1] <= bounds[3]
            && bounds[2] + BOUNDS_PAD >= 0.
            && bounds[3] + BOUNDS_PAD >= 0.
            && bounds[0] - BOUNDS_PAD <= width as f32
            && bounds[1] - BOUNDS_PAD <= height as f32
            && rectangles.all(|instance| instance.rect == first)
        {
            return None;
        }
        let cell_x = width.div_ceil(MAX_AXIS_CELLS).max(MIN_CELL_PIXELS);
        let cell_y = height.div_ceil(MAX_AXIS_CELLS).max(MIN_CELL_PIXELS);
        let cols = width.div_ceil(cell_x);
        let rows = height.div_ceil(cell_y);
        let mut index = Self {
            cols,
            rows,
            cell_x,
            cell_y,
            grid: (0..cols * rows).map(|_| Vec::new()).collect(),
            global: Vec::new(),
            prefix: Vec::with_capacity(batches.len() + 1),
        };
        index.prefix.push(0);
        let mut references = 0usize;
        let mut prefix = 0usize;
        for (batch, b) in batches.iter().enumerate() {
            prefix += record_count(b);
            index.prefix.push(prefix);
            let batch = batch as u32;
            if let Some(instances) = static_rectangles(b) {
                for (i, instance) in instances.iter().enumerate() {
                    let key = Contributor {
                        batch,
                        rect: i as u32,
                    };
                    let r = instance.rect;
                    let bounds = [
                        r.origin.x * scale,
                        r.origin.y * scale,
                        (r.origin.x + r.size.width) * scale,
                        (r.origin.y + r.size.height) * scale,
                    ];
                    let [x0, y0, x1, y1] = bounds;
                    if !bounds.iter().all(|x| x.is_finite()) || x0 > x1 || y0 > y1 {
                        index.global.push(key);
                        references += 1;
                        continue;
                    }
                    // Same conservative reach as the actual signature's
                    // bounds_touch. Keep touching endpoints, including
                    // exactly-on-cell-boundary and target edges. The clip
                    // check still happens in hash_backdrop_source: intersecting
                    // geometry with scissor here could change old signatures.
                    let (x0, y0, x1, y1) = (
                        x0 - BOUNDS_PAD,
                        y0 - BOUNDS_PAD,
                        x1 + BOUNDS_PAD,
                        y1 + BOUNDS_PAD,
                    );
                    if x1 < 0. || y1 < 0. || x0 > width as f32 || y0 > height as f32 {
                        continue;
                    }
                    let [left, top, right, bottom] = index.cell_range(
                        x0.floor().clamp(0., width as f32) as u32,
                        y0.floor().clamp(0., height as f32) as u32,
                        x1.ceil().clamp(0., width as f32) as u32,
                        y1.ceil().clamp(0., height as f32) as u32,
                    );
                    let cells = (right - left + 1) as usize * (bottom - top + 1) as usize;
                    if cells > MAX_CELLS_PER_RECT {
                        index.global.push(key);
                        references += 1;
                    } else {
                        references += cells;
                        for y in top..=bottom {
                            for x in left..=right {
                                index.grid[(y * cols + x) as usize].push(key);
                            }
                        }
                    }
                    if references > MAX_REFERENCES {
                        return None;
                    }
                }
            } else {
                index.global.push(Contributor { batch, rect: WHOLE });
                references += 1;
            }
        }
        // A scene concentrated in one cell (or with mostly global inputs)
        // can't win. Keep its old streaming signature path instead.
        let largest = index.grid.iter().map(Vec::len).max().unwrap_or(0);
        #[cfg(test)]
        INDEX_SCRATCH_BYTES.with(|m| m.set(m.get().max(index.scratch_bytes())));
        if (largest + index.global.len()).saturating_mul(4) >= count.saturating_mul(3) {
            return None;
        }
        Some(index)
    }

    fn cell_range(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> [u32; 4] {
        [
            (x0 / self.cell_x).min(self.cols - 1),
            (y0 / self.cell_y).min(self.rows - 1),
            (x1 / self.cell_x).min(self.cols - 1),
            (y1 / self.cell_y).min(self.rows - 1),
        ]
    }

    /// Fill in sorted unique original ordinals before `end`. The fallback
    /// deliberately avoids even sorting a dense or huge query.
    pub(super) fn candidates(
        &self,
        region: PixelRect,
        end: usize,
        out: &mut Vec<Contributor>,
    ) -> bool {
        out.clear();
        let [left, top, right, bottom] =
            self.cell_range(region.x, region.y, region.right(), region.bottom());
        let before = |keys: &[Contributor]| keys.partition_point(|k| (k.batch as usize) < end);
        let mut n = before(&self.global);
        for y in top..=bottom {
            for x in left..=right {
                n += before(&self.grid[(y * self.cols + x) as usize]);
            }
        }
        if self.prefix[end] < MIN_RECORDS
            || n.saturating_mul(4) >= self.prefix[end].saturating_mul(3)
        {
            return false;
        }
        out.reserve(n);
        out.extend_from_slice(&self.global[..before(&self.global)]);
        for y in top..=bottom {
            for x in left..=right {
                let bucket = &self.grid[(y * self.cols + x) as usize];
                out.extend_from_slice(&bucket[..before(bucket)]);
            }
        }
        out.sort_unstable();
        out.dedup();
        #[cfg(test)]
        INDEX_SCRATCH_BYTES.with(|m| {
            m.set(
                m.get().max(
                    self.scratch_bytes() + out.capacity() * std::mem::size_of::<Contributor>(),
                ),
            )
        });
        true
    }

    #[cfg(test)]
    fn scratch_bytes(&self) -> usize {
        self.grid.capacity() * std::mem::size_of::<Vec<Contributor>>()
            + self
                .grid
                .iter()
                .map(|v| v.capacity() * std::mem::size_of::<Contributor>())
                .sum::<usize>()
            + self.global.capacity() * std::mem::size_of::<Contributor>()
            + self.prefix.capacity() * std::mem::size_of::<usize>()
    }
}

fn static_rectangles(batch: &DrawBatch) -> Option<&[RectangleInstance]> {
    match batch {
        DrawBatch::Rectangles {
            clip: ClipState::Unbounded | ClipState::Rect(ClipRect { soft: 0, .. }),
            instances,
            ..
        } if instances.len() < WHOLE as usize => Some(instances),
        _ => None,
    }
}
fn record_count(batch: &DrawBatch) -> usize {
    static_rectangles(batch).map_or(1, |r| r.len())
}

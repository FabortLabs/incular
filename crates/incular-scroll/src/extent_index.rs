mod sparse;
use sparse::SparseExtents;

use std::{cell::RefCell, rc::Rc};

/// A shared, chunked prefix index for lazily measured item extents.
///
/// Rows begin at `estimated_extent` and can be corrected independently once a
/// viewport has laid them out. Offset/index conversion is logarithmic in the
/// number of chunks, so seeking to a distant row never requires measuring the
/// rows before it. Structural mutations retain measurements where possible and
/// invalidate only the affected logical mapping.
#[derive(Clone)]
pub struct MeasuredExtentIndex {
    state: Rc<RefCell<MeasuredExtentState>>,
    metrics: Rc<ExtentIndexCounters>,
}

impl std::fmt::Debug for MeasuredExtentIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasuredExtentIndex")
            .field("len", &self.len())
            .field("estimated_extent", &self.estimated_extent())
            .field("total_extent", &self.total_extent())
            .field("measured_count", &self.measured_count())
            .finish()
    }
}

impl PartialEq for MeasuredExtentIndex {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

const EXTENT_CHUNK_SIZE: usize = 256;

/// Dense indexes reserve one slot per row, even before it is measured.
/// Measurements admit only finite extents, so an unused NaN bit pattern
/// can represent an estimate without a discriminant or losing signed zero.
#[derive(Clone, Copy)]
struct ExtentSample(u32);

impl ExtentSample {
    const UNMEASURED: Self = Self(u32::MAX);

    fn measured(value: f32) -> Self {
        Self(value.to_bits())
    }

    fn get(self) -> Option<f32> {
        (self.0 != Self::UNMEASURED.0).then_some(f32::from_bits(self.0))
    }
}

#[derive(Clone)]
struct ExtentChunk {
    /// Whole chunks nobody has measured a row of share one allocation, so an
    /// index costs little per row until rows are laid out. Edits go through
    /// [`Rc::make_mut`].
    values: Rc<Vec<ExtentSample>>,
    measured_sum: f64,
    measured: usize,
}

impl ExtentChunk {
    fn unmeasured(count: usize) -> Self {
        thread_local! {
            static WHOLE: Rc<Vec<ExtentSample>> =
                Rc::new(vec![ExtentSample::UNMEASURED; EXTENT_CHUNK_SIZE]);
        }
        Self {
            values: if count == EXTENT_CHUNK_SIZE {
                WHOLE.with(Rc::clone)
            } else {
                Rc::new(vec![ExtentSample::UNMEASURED; count])
            },
            measured_sum: 0.,
            measured: 0,
        }
    }

    fn rebuild(&mut self) {
        self.measured_sum = self
            .values
            .iter()
            .filter_map(|value| value.get())
            .map(f64::from)
            .sum();
        self.measured = self
            .values
            .iter()
            .filter(|value| value.get().is_some())
            .count();
    }
}

/// Compact Fenwick tree over chunks. It deliberately indexes chunks rather
/// than items, keeping 1M-row indexes small while preserving logarithmic
/// lookup for mature measurements.
#[derive(Clone, Default)]
struct Fenwick(Vec<f64>);

impl Fenwick {
    fn from_values(values: impl IntoIterator<Item = f64>) -> Self {
        let mut tree = Self(values.into_iter().collect());
        for cursor in 1..=tree.0.len() {
            let parent = cursor + cursor.isolate_lowest_one();
            if parent <= tree.0.len() {
                tree.0[parent - 1] += tree.0[cursor - 1];
            }
        }
        tree
    }

    fn prefix(&self, mut end: usize) -> f64 {
        let mut sum = 0.;
        end = end.min(self.0.len());
        while end > 0 {
            sum += self.0[end - 1];
            end &= end - 1;
        }
        sum
    }

    fn add(&mut self, mut index: usize, delta: f64) {
        index += 1;
        while index <= self.0.len() {
            self.0[index - 1] += delta;
            index += index.isolate_lowest_one();
        }
    }

    /// First zero-based slot whose inclusive prefix is strictly greater than
    /// `target` (`len` when every prefix is at most the target), and the
    /// prefix before that slot, found in the same descent.
    fn upper_bound_and_prefix(&self, target: f64) -> (usize, f64) {
        let mut index = 0usize;
        let mut accumulated = 0.;
        let mut bit = self.top_bit();
        while bit != 0 {
            let next = index + bit;
            if next <= self.0.len() {
                let prefix = accumulated + self.0[next - 1];
                if prefix <= target {
                    index = next;
                    accumulated = prefix;
                }
            }
            bit >>= 1;
        }
        (index, accumulated)
    }

    /// The largest power of two at most `len` (zero when empty), where a
    /// descent starts so it can reach every slot up to `len` itself.
    fn top_bit(&self) -> usize {
        self.0.len().checked_ilog2().map_or(0, |log| 1 << log)
    }

    fn upper_bound_with(&self, target: f64, additional: impl Fn(usize) -> f64) -> usize {
        let mut index = 0usize;
        let mut accumulated = 0.;
        let mut bit = self.top_bit();
        while bit != 0 {
            let next = index + bit;
            if next <= self.0.len() {
                let prefix = accumulated + (self.0[next - 1] + additional(next - 1));
                if prefix <= target {
                    index = next;
                    accumulated = prefix;
                }
            }
            bit >>= 1;
        }
        index
    }
}

#[derive(Clone)]
struct AlternatingEstimate {
    odd_extent: f32,
    unmeasured_odd: Fenwick,
}

#[derive(Clone)]
struct MeasuredExtentState {
    estimate: f32,
    alternating_estimate: Option<AlternatingEstimate>,
    sparse: Option<Box<SparseExtents>>,
    chunks: Vec<ExtentChunk>,
    measured_extent_tree: Fenwick,
    unmeasured_count_tree: Fenwick,
    count_tree: Fenwick,
    /// Every chunk but the last holds exactly [`EXTENT_CHUNK_SIZE`] rows, so
    /// a row's chunk is its index divided by the chunk size. Set with the
    /// count tree.
    uniform_chunks: bool,
    revision: u64,
    structure_revision: u64,
}

/// Structural operation counts for one variable-extent index. These expose
/// lookup, materialization, and transfer-enumeration work without relying on
/// wall-clock timings. The counters use interior `Cell` storage and are
/// shared by index clones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExtentIndexMetrics {
    /// `offset_for_index` calls (index → offset direction).
    pub index_to_offset_queries: u64,
    /// `index_at_offset` calls (offset → index direction).
    pub offset_to_index_queries: u64,
    /// Viewport range computations (no building, pure arithmetic).
    pub viewport_queries: u64,
    /// Exact post-layout extent updates applied to the tree.
    pub extent_updates: u64,
    /// Chunks inspected while enumerating recorded extents.
    pub enumeration_chunks: u64,
    /// Slots inspected in nonempty chunks while enumerating recorded extents.
    pub enumeration_slots: u64,
}

/// Interior shared counters; `Rc`-shared across clones of the index so every
/// handle reports the same structural history.
#[derive(Default)]
struct ExtentIndexCounters {
    index_to_offset: std::cell::Cell<u64>,
    offset_to_index: std::cell::Cell<u64>,
    viewport_queries: std::cell::Cell<u64>,
    extent_updates: std::cell::Cell<u64>,
    enumeration_chunks: std::cell::Cell<u64>,
    enumeration_slots: std::cell::Cell<u64>,
}
impl ExtentIndexCounters {
    #[must_use]
    fn snapshot(&self) -> ExtentIndexMetrics {
        ExtentIndexMetrics {
            index_to_offset_queries: self.index_to_offset.get(),
            offset_to_index_queries: self.offset_to_index.get(),
            viewport_queries: self.viewport_queries.get(),
            extent_updates: self.extent_updates.get(),
            enumeration_chunks: self.enumeration_chunks.get(),
            enumeration_slots: self.enumeration_slots.get(),
        }
    }
}

fn clamped_offset(offset: f64) -> f32 {
    offset.min(f64::from(f32::MAX)) as f32
}

impl MeasuredExtentState {
    /// Rotate only the affected slices. Keep the original allocations and
    /// the exact same chunk boundaries and summation order as a full rebuild.
    fn rotate_uniform_move(&mut self, from: usize, to: usize) {
        let first = from.min(to);
        let last = from.max(to);
        let first_chunk = first / EXTENT_CHUNK_SIZE;
        let last_chunk = last / EXTENT_CHUNK_SIZE;
        let mut carry = self.chunks[from / EXTENT_CHUNK_SIZE].values[from % EXTENT_CHUNK_SIZE];
        let mut shift = |index: usize, chunk: &mut ExtentChunk| {
            let start = if index == first_chunk {
                first % EXTENT_CHUNK_SIZE
            } else {
                0
            };
            let end = if index == last_chunk {
                last % EXTENT_CHUNK_SIZE + 1
            } else {
                chunk.values.len()
            };
            if chunk.measured == 0 && carry.get().is_none() {
                // Every row looks the same: leave a shared chunk shared.
                chunk.measured_sum = 0.;
                return;
            }
            let slice = &mut Rc::make_mut(&mut chunk.values)[start..end];
            if from < to {
                let displaced = slice[0];
                slice.copy_within(1.., 0);
                *slice.last_mut().expect("move slices are nonempty") = carry;
                carry = displaced;
            } else {
                let tail = slice.len() - 1;
                let displaced = slice[tail];
                slice.copy_within(..tail, 1);
                slice[0] = carry;
                carry = displaced;
            }
            chunk.rebuild();
        };
        let affected = self.chunks[first_chunk..=last_chunk].iter_mut().enumerate();
        if from < to {
            for (offset, chunk) in affected.rev() {
                shift(first_chunk + offset, chunk);
            }
        } else {
            for (offset, chunk) in affected {
                shift(first_chunk + offset, chunk);
            }
        }
        // The old materialization re-summed every chunk; do so even for
        // untouched measured chunks to preserve floating-point rounding.
        let (prefix, rest) = self.chunks.split_at_mut(first_chunk);
        let suffix = &mut rest[last_chunk - first_chunk + 1..];
        for chunk in prefix.iter_mut().chain(suffix) {
            if chunk.measured == 0 {
                chunk.measured_sum = 0.;
            } else {
                chunk.rebuild();
            }
        }
    }

    fn rebuild_trees(&mut self) {
        self.measured_extent_tree =
            Fenwick::from_values(self.chunks.iter().map(|chunk| chunk.measured_sum));
        self.unmeasured_count_tree = Fenwick::from_values(
            self.chunks
                .iter()
                .map(|chunk| (chunk.values.len() - chunk.measured) as f64),
        );
        self.count_tree =
            Fenwick::from_values(self.chunks.iter().map(|chunk| chunk.values.len() as f64));
        self.uniform_chunks = self.chunks.split_last().is_none_or(|(_, full)| {
            full.iter()
                .all(|chunk| chunk.values.len() == EXTENT_CHUNK_SIZE)
        });
        if self.alternating_estimate.is_some() {
            let unmeasured_odd = self.build_unmeasured_odd();
            if let Some(estimate) = &mut self.alternating_estimate {
                estimate.unmeasured_odd = unmeasured_odd;
            }
        }
    }

    fn build_unmeasured_odd(&self) -> Fenwick {
        let mut start = 0;
        Fenwick::from_values(self.chunks.iter().map(|chunk| {
            let skip = if start % 2 == 0 { 1 } else { 0 };
            let mut odd = (chunk.values.len() + start % 2) / 2;
            if chunk.measured != 0 {
                odd -= chunk
                    .values
                    .iter()
                    .skip(skip)
                    .step_by(2)
                    .filter(|value| value.get().is_some())
                    .count();
            }
            start += chunk.values.len();
            odd as f64
        }))
    }

    fn estimate_at(&self, index: usize) -> f32 {
        if !index.is_multiple_of(2)
            && let Some(pattern) = &self.alternating_estimate
        {
            return pattern.odd_extent;
        }
        self.estimate
    }

    fn len(&self) -> usize {
        self.sparse.as_ref().map_or_else(
            || self.count_tree.prefix(self.chunks.len()) as usize,
            |sparse| sparse.len,
        )
    }

    fn odd_estimate(&self) -> f32 {
        self.alternating_estimate
            .as_ref()
            .map_or(self.estimate, |pattern| pattern.odd_extent)
    }

    fn extent_prefix(&self, end: usize) -> f64 {
        let measured = self.measured_extent_tree.prefix(end);
        let unmeasured = self.unmeasured_count_tree.prefix(end);
        measured + self.estimated_sum(unmeasured, |pattern| pattern.unmeasured_odd.prefix(end))
    }

    fn estimated_sum(
        &self,
        unmeasured: f64,
        odd_count: impl FnOnce(&AlternatingEstimate) -> f64,
    ) -> f64 {
        let estimate = f64::from(self.estimate);
        if let Some(pattern) = &self.alternating_estimate {
            let odd = odd_count(pattern);
            (unmeasured - odd) * estimate + odd * f64::from(pattern.odd_extent)
        } else {
            unmeasured * estimate
        }
    }

    fn extent_upper_bound(&self, target: f64) -> usize {
        self.measured_extent_tree.upper_bound_with(target, |block| {
            self.estimated_sum(self.unmeasured_count_tree.0[block], |pattern| {
                pattern.unmeasured_odd.0[block]
            })
        })
    }

    /// The chunk holding `index` and its slot there, or `None` past the end.
    ///
    /// The count tree holds whole numbers, so the prefix gathered while
    /// descending equals [`Fenwick::prefix`] of the chunk exactly. An index
    /// past the end descends to `chunks.len()`; the slot is still checked
    /// against its chunk so a lookup can never index past it.
    fn locate(&self, index: usize) -> Option<(usize, usize)> {
        if self.uniform_chunks {
            let (chunk, local) = (index / EXTENT_CHUNK_SIZE, index % EXTENT_CHUNK_SIZE);
            return self
                .chunks
                .get(chunk)
                .is_some_and(|values| local < values.values.len())
                .then_some((chunk, local));
        }
        let (chunk, before) = self.count_tree.upper_bound_and_prefix(index as f64);
        let local = index - before as usize;
        self.chunks
            .get(chunk)
            .is_some_and(|values| local < values.values.len())
            .then_some((chunk, local))
    }

    /// The chunk holding `index` and its slot there. `index` is in range.
    fn locate_in_range(&self, index: usize) -> (usize, usize) {
        if self.uniform_chunks {
            return (index / EXTENT_CHUNK_SIZE, index % EXTENT_CHUNK_SIZE);
        }
        let (chunk, before) = self.count_tree.upper_bound_and_prefix(index as f64);
        (chunk, index - before as usize)
    }

    /// Removes rows `start..end` (non-empty, in range) from the chunks they
    /// fall in, dropping chunks left empty and joining small neighbours. Other
    /// chunks are untouched, so a removal costs the rows it covers, not the
    /// whole index. The caller rebuilds the trees.
    fn remove_from_chunks(&mut self, start: usize, end: usize) {
        let (mut chunk, mut local) = self.locate_in_range(start);
        let mut left = end - start;
        while left > 0 {
            let values = Rc::make_mut(&mut self.chunks[chunk].values);
            let take = (values.len() - local).min(left);
            values.drain(local..local + take);
            left -= take;
            if values.is_empty() {
                self.chunks.remove(chunk);
            } else {
                self.chunks[chunk].rebuild();
                chunk += 1;
            }
            local = 0;
        }
        // `chunk` now follows the edit: join what is left on either side.
        self.join_with_previous(chunk);
        self.join_with_previous(chunk.saturating_sub(1));
    }

    /// Joins `chunk` onto the one before it when both fit in one, so
    /// scattered removals cannot leave a long list in ever smaller chunks.
    fn join_with_previous(&mut self, chunk: usize) {
        if chunk == 0
            || chunk >= self.chunks.len()
            || self.chunks[chunk - 1].values.len() + self.chunks[chunk].values.len()
                > EXTENT_CHUNK_SIZE
        {
            return;
        }
        let next = self.chunks.remove(chunk);
        let previous = &mut self.chunks[chunk - 1];
        Rc::make_mut(&mut previous.values).extend_from_slice(&next.values);
        previous.rebuild();
    }

    /// Chunk and slot of row `index`, counting chunk lengths directly, for
    /// use between a chunk edit and the tree rebuild. `index` may equal the
    /// row count: it then names the end of the last chunk.
    fn locate_by_scan(&self, mut index: usize) -> (usize, usize) {
        for (chunk, values) in self.chunks.iter().enumerate() {
            let len = values.values.len();
            if index < len || chunk + 1 == self.chunks.len() {
                return (chunk, index);
            }
            index -= len;
        }
        unreachable!("a moved row leaves at least one chunk")
    }

    /// Extent of the rows of `chunk` before slot `local`.
    fn chunk_prefix(&self, chunk: usize, local: usize) -> f64 {
        // Within a chunk, a uniform f32 estimate times the row count is
        // exact in f64. Alternating estimates retain their summation order.
        if self.chunks[chunk].measured == 0 && self.alternating_estimate.is_none() {
            return f64::from(self.estimate) * local as f64;
        }
        let first = if self.alternating_estimate.is_some() {
            self.count_tree.prefix(chunk) as usize
        } else {
            0
        };
        self.chunks[chunk].values[..local]
            .iter()
            .enumerate()
            .map(|(local, value)| {
                f64::from(
                    value
                        .get()
                        .unwrap_or_else(|| self.estimate_at(first + local)),
                )
            })
            .sum::<f64>()
    }

    fn offset_for_index(&self, index: usize) -> f64 {
        if let Some(sparse) = &self.sparse {
            return sparse.offset(index, self.estimate, self.odd_estimate());
        }
        if index >= self.len() {
            return self.extent_prefix(self.chunks.len());
        }
        let (chunk_index, local) = self.locate_in_range(index);
        self.extent_prefix(chunk_index) + self.chunk_prefix(chunk_index, local)
    }

    /// Returns the clamped offset of every index in `range.start..=range.end`.
    ///
    /// One lookup finds the first row; each offset after it adds one row's
    /// extent to a running sum instead of summing its chunk again. The sum
    /// accumulates in the order the single lookup adds it, so every value is
    /// bit-identical to the lookup's.
    fn offsets_for_range(&self, range: std::ops::Range<usize>, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(range.len() + 1);
        let len = self.len();
        if let Some(sparse) = &self.sparse {
            let mut offset = self.offset_for_index(range.start);
            out.push(clamped_offset(offset));
            // Seek once, then merge the ordered measurements with the
            // requested rows. Missing rows use the estimate for their parity.
            let rows = range.start..range.end.min(len);
            if sparse
                .measurements
                .last_key_value()
                .is_none_or(|(&last, _)| last < range.start)
            {
                out.extend(rows.map(|index| {
                    offset += f64::from(self.estimate_at(index));
                    clamped_offset(offset)
                }));
            } else {
                let mut measured = sparse.measurements.range(range.start..).peekable();
                out.extend(rows.map(|index| {
                    let extent = measured
                        .next_if(|&(&row, _)| row == index)
                        .map_or_else(|| self.estimate_at(index), |(_, &extent)| extent);
                    offset += f64::from(extent);
                    clamped_offset(offset)
                }));
            }
            out.resize(range.len() + 1, clamped_offset(offset));
            return;
        }
        // Restart at chunk boundaries to preserve the prefix sum order.
        let mut index = range.start;
        while index < len && index <= range.end {
            let (chunk, local) = self.locate_in_range(index);
            let before = self.extent_prefix(chunk);
            let mut sum = self.chunk_prefix(chunk, local);
            let rows = &self.chunks[chunk].values[local..];
            let count = rows.len().min(range.end - index + 1);
            out.extend(rows[..count].iter().enumerate().map(|(i, value)| {
                let edge = clamped_offset(before + sum);
                sum += f64::from(value.get().unwrap_or_else(|| self.estimate_at(index + i)));
                edge
            }));
            index += count;
        }
        if range.end >= len {
            out.resize(
                range.len() + 1,
                clamped_offset(self.extent_prefix(self.chunks.len())),
            );
        }
    }
}

impl MeasuredExtentIndex {
    /// Creates `item_count` unmeasured rows using `estimated_extent`.
    #[must_use]
    pub fn new(item_count: usize, estimated_extent: f32) -> Self {
        let metrics = Rc::new(ExtentIndexCounters::default());
        assert!(
            estimated_extent.is_finite() && estimated_extent > 0.,
            "estimated extent must be positive and finite"
        );
        let chunks = (0..item_count)
            .step_by(EXTENT_CHUNK_SIZE)
            .map(|start| ExtentChunk::unmeasured((item_count - start).min(EXTENT_CHUNK_SIZE)))
            .collect::<Vec<_>>();
        let mut state = MeasuredExtentState {
            estimate: estimated_extent,
            alternating_estimate: None,
            sparse: None,
            chunks,
            measured_extent_tree: Fenwick::default(),
            unmeasured_count_tree: Fenwick::default(),
            count_tree: Fenwick::default(),
            uniform_chunks: true,
            revision: 0,
            structure_revision: 0,
        };
        state.rebuild_trees();
        Self {
            state: Rc::new(RefCell::new(state)),
            metrics,
        }
    }

    /// Creates a provisional range without allocating storage for
    /// unmeasured slots. Suitable for lazy builders with no known count.
    #[doc(hidden)]
    #[must_use]
    pub fn new_sparse(item_count: usize, estimated_extent: f32) -> Self {
        let index = Self::new(0, estimated_extent);
        index.state.borrow_mut().sparse = Some(Box::new(SparseExtents::new(item_count)));
        index
    }

    /// Creates an index with per-item initial estimates. Estimates are used
    /// for seeking and virtualization immediately, then can be replaced by
    /// exact post-layout measurements without changing child identity.
    #[must_use]
    pub fn with_estimates(
        item_count: usize,
        fallback_extent: f32,
        estimate: impl Fn(usize) -> f32,
    ) -> Self {
        let index = Self::new(item_count, fallback_extent);
        for item in 0..item_count {
            let extent = estimate(item);
            if extent.is_finite() && extent >= 0. {
                index.set_measured_extent(item, extent);
            }
        }
        index
    }

    /// Structural operation counters since creation. Shared across clones.
    #[must_use]
    pub fn metrics(&self) -> ExtentIndexMetrics {
        self.metrics.snapshot()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.state.borrow().len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    #[must_use]
    pub fn estimated_extent(&self) -> f32 {
        self.state.borrow().estimate
    }
    /// Changes the provisional size of unmeasured rows without touching
    /// any recorded row or rebuilding the index.
    pub fn set_unmeasured_estimate(&self, estimate: f32) -> bool {
        if !estimate.is_finite() || estimate <= 0. {
            return false;
        }
        let mut state = self.state.borrow_mut();
        if state.estimate == estimate && state.alternating_estimate.is_none() {
            return false;
        }
        state.estimate = estimate;
        state.alternating_estimate = None;
        state.revision += 1;
        true
    }

    /// The provisional even and odd extents, if an alternating sample is set.
    #[must_use]
    pub fn alternating_unmeasured_estimate(&self) -> Option<(f32, f32)> {
        let state = self.state.borrow();
        Some((
            state.estimate,
            state.alternating_estimate.as_ref()?.odd_extent,
        ))
    }

    /// Uses separate provisional extents for items and separators. Either
    /// may be zero. Recorded measurements always take precedence.
    pub fn set_alternating_unmeasured_estimate(&self, even: f32, odd: f32) -> bool {
        if !even.is_finite() || !odd.is_finite() || even < 0. || odd < 0. || even + odd == 0. {
            return false;
        }
        let mut state = self.state.borrow_mut();
        if state.estimate == even
            && state
                .alternating_estimate
                .as_ref()
                .is_some_and(|p| p.odd_extent == odd)
        {
            return false;
        }
        state.estimate = even;
        if let Some(pattern) = &mut state.alternating_estimate {
            pattern.odd_extent = odd;
        } else {
            state.alternating_estimate = Some(AlternatingEstimate {
                odd_extent: odd,
                unmeasured_odd: state.build_unmeasured_odd(),
            });
        }
        state.revision += 1;
        true
    }

    #[must_use]
    pub fn total_extent(&self) -> f32 {
        let state = self.state.borrow();
        clamped_offset(state.offset_for_index(state.len()))
    }
    #[must_use]
    pub fn measured_count(&self) -> usize {
        let state = self.state.borrow();
        if let Some(sparse) = &state.sparse {
            return sparse.measurements.len();
        }
        state.chunks.iter().map(|chunk| chunk.measured).sum()
    }
    /// Indices holding recorded measurements, in order. Every chunk is
    /// visited, while slots are scanned only in chunks with measurements.
    /// Work is O(chunks + slots in nonempty chunks). Framework-internal.
    #[doc(hidden)]
    pub fn measured_indices(&self) -> Vec<usize> {
        let state = self.state.borrow();
        if let Some(sparse) = &state.sparse {
            self.metrics
                .enumeration_slots
                .set(self.metrics.enumeration_slots.get() + sparse.measurements.len() as u64);
            return sparse.measurements.keys().copied().collect();
        }
        let mut out = Vec::new();
        let mut base = 0;
        for chunk in &state.chunks {
            self.metrics
                .enumeration_chunks
                .set(self.metrics.enumeration_chunks.get() + 1);
            if chunk.measured == 0 {
                base += chunk.values.len();
                continue;
            }
            for (local, value) in chunk.values.iter().enumerate() {
                self.metrics
                    .enumeration_slots
                    .set(self.metrics.enumeration_slots.get() + 1);
                if value.get().is_some() {
                    out.push(base + local);
                }
            }
            base += chunk.values.len();
        }
        out
    }

    /// Changes whenever an extent or the logical structure changes.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }
    /// Changes only for insertions, removals, moves, and resizes.
    #[must_use]
    pub fn structure_revision(&self) -> u64 {
        self.state.borrow().structure_revision
    }

    /// Returns the estimated or measured leading offset of `index`.
    #[must_use]
    pub fn offset_for_index(&self, index: usize) -> f32 {
        self.metrics
            .index_to_offset
            .set(self.metrics.index_to_offset.get() + 1);
        clamped_offset(self.state.borrow().offset_for_index(index))
    }

    /// The leading offset of every row in `range`, then the trailing edge of
    /// its last row: `range.len() + 1` values, each exactly
    /// [`Self::offset_for_index`] of its index.
    ///
    /// A viewport laying out its materialized rows needs both edges of each;
    /// this walks the rows once instead of looking every edge up on its own.
    #[must_use]
    pub fn offsets_for_range(&self, range: std::ops::Range<usize>) -> Vec<f32> {
        let mut offsets = Vec::new();
        self.offsets_for_range_into(range, &mut offsets);
        offsets
    }

    /// [`Self::offsets_for_range`] into `out`, replacing what it holds. A
    /// layout that keeps `out` between passes reuses its allocation.
    pub fn offsets_for_range_into(&self, range: std::ops::Range<usize>, out: &mut Vec<f32>) {
        self.metrics
            .index_to_offset
            .set(self.metrics.index_to_offset.get() + 1);
        let range = range.start..range.end.max(range.start);
        self.state.borrow().offsets_for_range(range, out);
    }

    /// Returns the row containing `offset`, clamped to the final row.
    #[must_use]
    pub fn index_at_offset(&self, offset: f32) -> Option<usize> {
        self.metrics
            .offset_to_index
            .set(self.metrics.offset_to_index.get() + 1);
        let state = self.state.borrow();
        if state.len() == 0 {
            return None;
        }
        let target = f64::from(offset.max(0.));
        if let Some(sparse) = &state.sparse {
            return Some(sparse.index_at_offset(target, state.estimate, state.odd_estimate()));
        }
        let chunk = state.extent_upper_bound(target).min(state.chunks.len() - 1);
        let before_extent = state.extent_prefix(chunk);
        let before_count = state.count_tree.prefix(chunk) as usize;
        let mut cursor = before_extent;
        for (local, value) in state.chunks[chunk].values.iter().enumerate() {
            cursor += f64::from(
                value
                    .get()
                    .unwrap_or_else(|| state.estimate_at(before_count + local)),
            );
            if cursor > target {
                return Some(before_count + local);
            }
        }
        Some(state.len() - 1)
    }

    /// Computes the bounded logical range that intersects a viewport plus
    /// `cache_extent`. This does no row building or measuring.
    #[must_use]
    pub fn materialized_range(
        &self,
        scroll_offset: f32,
        viewport_extent: f32,
        cache_extent: f32,
    ) -> std::ops::Range<usize> {
        self.range_for_window(scroll_offset, viewport_extent, cache_extent, false)
    }

    /// Like [`Self::materialized_range`], but with Flutter's sliver child-range
    /// edges (`rendering/sliver_list.dart:51-53`): a row that ends exactly at
    /// the leading cache edge is included, and a row that starts exactly at the
    /// trailing cache edge is excluded.
    #[must_use]
    pub fn flutter_child_range(
        &self,
        scroll_offset: f32,
        viewport_extent: f32,
        cache_extent: f32,
    ) -> std::ops::Range<usize> {
        self.range_for_window(scroll_offset, viewport_extent, cache_extent, true)
    }

    fn range_for_window(
        &self,
        scroll_offset: f32,
        viewport_extent: f32,
        cache_extent: f32,
        flutter_edges: bool,
    ) -> std::ops::Range<usize> {
        let count = self.len();
        if count == 0 {
            return 0..0;
        }
        self.metrics
            .viewport_queries
            .set(self.metrics.viewport_queries.get() + 1);
        let start_offset = (scroll_offset - cache_extent.max(0.)).max(0.);
        let end_offset = (scroll_offset.max(0.) + viewport_extent.max(0.) + cache_extent.max(0.))
            .max(start_offset);
        if !flutter_edges {
            let start = self.index_at_offset(start_offset).unwrap_or(0);
            let end = self
                .index_at_offset(end_offset)
                .map_or(count, |index| index.saturating_add(1).min(count));
            return start..end.max(start);
        }
        let first = self.index_at_offset(start_offset).unwrap_or(0);
        let start = if first > 0 && self.offset_for_index(first) == start_offset {
            first - 1
        } else {
            first
        };
        let end = self.index_at_offset(end_offset).map_or(count, |index| {
            if self.offset_for_index(index) >= end_offset {
                index
            } else {
                index.saturating_add(1)
            }
            .min(count)
        });
        start..end.max(start)
    }

    /// Returns the recorded measurement for `index, or `None` when the
    /// row still uses an estimate (or the index is out of range).
    /// Framework-internal: compatible-state transfer reads this to carry
    /// measurements across delegate replacements.
    #[doc(hidden)]
    pub fn measured_extent(&self, index: usize) -> Option<f32> {
        let state = self.state.borrow();
        if let Some(sparse) = &state.sparse {
            return sparse.measurements.get(&index).copied();
        }
        let (chunk_index, local) = state.locate(index)?;
        state.chunks[chunk_index].values[local].get()
    }

    /// Records an exact post-layout extent. Returns whether it changed.
    pub fn set_measured_extent(&self, index: usize, extent: f32) -> bool {
        if !extent.is_finite() || extent < 0. {
            return false;
        }
        let mut state = self.state.borrow_mut();
        if let Some(sparse) = &mut state.sparse {
            if !sparse.set(index, Some(extent)) {
                return false;
            }
            state.revision += 1;
            self.metrics
                .extent_updates
                .set(self.metrics.extent_updates.get() + 1);
            return true;
        }
        let Some((chunk_index, local)) = state.locate(index) else {
            return false;
        };
        let chunk = &mut state.chunks[chunk_index];
        let previous = chunk.values[local].get();
        if previous == Some(extent) {
            return false;
        }
        if previous.is_none() {
            chunk.measured += 1;
        }
        Rc::make_mut(&mut chunk.values)[local] = ExtentSample::measured(extent);
        let delta = f64::from(extent) - f64::from(previous.unwrap_or(0.));
        chunk.measured_sum += delta;
        state.measured_extent_tree.add(chunk_index, delta);
        if previous.is_none() {
            state.unmeasured_count_tree.add(chunk_index, -1.);
            if !index.is_multiple_of(2)
                && let Some(pattern) = &mut state.alternating_estimate
            {
                pattern.unmeasured_odd.add(chunk_index, -1.);
            }
        }
        state.revision += 1;
        drop(state);
        self.metrics
            .extent_updates
            .set(self.metrics.extent_updates.get() + 1);
        true
    }

    /// Makes one row use the current estimate again.
    pub fn invalidate_extent(&self, index: usize) -> bool {
        let mut state = self.state.borrow_mut();
        if let Some(sparse) = &mut state.sparse {
            if !sparse.set(index, None) {
                return false;
            }
            state.revision += 1;
            return true;
        }
        let Some((chunk_index, local)) = state.locate(index) else {
            return false;
        };
        let chunk = &mut state.chunks[chunk_index];
        let Some(previous) = chunk.values[local].get() else {
            return false;
        };
        Rc::make_mut(&mut chunk.values)[local] = ExtentSample::UNMEASURED;
        chunk.measured -= 1;
        let delta = -f64::from(previous);
        chunk.measured_sum += delta;
        state.measured_extent_tree.add(chunk_index, delta);
        state.unmeasured_count_tree.add(chunk_index, 1.);
        if !index.is_multiple_of(2)
            && let Some(pattern) = &mut state.alternating_estimate
        {
            pattern.unmeasured_odd.add(chunk_index, 1.);
        }
        state.revision += 1;
        true
    }

    /// Resizes the logical list, preserving measurements in the retained
    /// prefix and creating unmeasured rows for growth.
    pub fn set_len(&self, len: usize) {
        let current = self.len();
        if current == len {
            return;
        }
        if len > current {
            self.insert(current, len - current);
        } else {
            self.remove(len..current);
        }
    }

    /// Inserts unmeasured rows. Existing measured rows after `index` retain
    /// their measured extents at their new logical indices.
    pub fn insert(&self, index: usize, count: usize) {
        if count == 0 {
            return;
        }
        let mut state = self.state.borrow_mut();
        let index = index.min(state.len());
        if let Some(sparse) = &mut state.sparse {
            let len = sparse
                .len
                .checked_add(count)
                .expect("sparse extent count overflow");
            sparse.remap(len, index, |item| {
                Some(if item >= index { item + count } else { item })
            });
            state.revision += 1;
            state.structure_revision += 1;
            return;
        }
        let (chunk_index, local) = state.locate(index).unwrap_or((state.chunks.len(), 0));
        let mut remaining = count;
        // Rows after the insertion point in its chunk, when they must follow
        // more new rows than fit in that chunk.
        let mut displaced = None;
        if let Some(chunk) = state.chunks.get_mut(chunk_index) {
            let take = remaining.min(EXTENT_CHUNK_SIZE);
            let values = Rc::make_mut(&mut chunk.values);
            values.splice(
                local..local,
                std::iter::repeat_n(ExtentSample::UNMEASURED, take),
            );
            remaining -= take;
            if remaining > 0 {
                displaced = Some(values.split_off(local + take));
            }
            chunk.rebuild();
        }
        let mut insert_at = if chunk_index < state.chunks.len() {
            chunk_index + 1
        } else {
            chunk_index
        };
        while remaining > 0 {
            let take = remaining.min(EXTENT_CHUNK_SIZE);
            state
                .chunks
                .insert(insert_at, ExtentChunk::unmeasured(take));
            insert_at += 1;
            remaining -= take;
        }
        if let Some(values) = displaced.filter(|values| !values.is_empty()) {
            let mut chunk = ExtentChunk {
                values: Rc::new(values),
                measured_sum: 0.,
                measured: 0,
            };
            chunk.rebuild();
            state.chunks.insert(insert_at, chunk);
        }
        // Split only touched/oversize chunks; all other chunk work remains bounded.
        let mut cursor = chunk_index.saturating_sub(1);
        while cursor < state.chunks.len() {
            if state.chunks[cursor].values.len() > EXTENT_CHUNK_SIZE * 2 {
                let tail =
                    Rc::make_mut(&mut state.chunks[cursor].values).split_off(EXTENT_CHUNK_SIZE);
                state.chunks[cursor].rebuild();
                let mut next = ExtentChunk {
                    values: Rc::new(tail),
                    measured_sum: 0.,
                    measured: 0,
                };
                next.rebuild();
                state.chunks.insert(cursor + 1, next);
            }
            if cursor > chunk_index + 1 {
                break;
            }
            cursor += 1;
        }
        state.rebuild_trees();
        state.revision += 1;
        state.structure_revision += 1;
    }

    /// Removes a logical range and its measurements.
    pub fn remove(&self, range: std::ops::Range<usize>) {
        let mut state = self.state.borrow_mut();
        let start = range.start.min(state.len());
        let end = range.end.min(state.len()).max(start);
        if start == end {
            return;
        }
        if let Some(sparse) = &mut state.sparse {
            let removed = end - start;
            sparse.remap(sparse.len - removed, start, |item| {
                if item < start {
                    Some(item)
                } else if item < end {
                    None
                } else {
                    Some(item - removed)
                }
            });
            state.revision += 1;
            state.structure_revision += 1;
            return;
        }
        if state.uniform_chunks {
            Self::remove_from_uniform_chunks(&mut state, start, end);
            state.rebuild_trees();
            state.revision += 1;
            state.structure_revision += 1;
            return;
        }
        state.remove_from_chunks(start, end);
        state.rebuild_trees();
        state.revision += 1;
        state.structure_revision += 1;
    }

    fn remove_from_uniform_chunks(state: &mut MeasuredExtentState, start: usize, end: usize) {
        let old_len = state.len();
        let new_len = old_len - (end - start);
        let mut write = start;
        let mut read = end;
        while read < old_len {
            let read_chunk = read / EXTENT_CHUNK_SIZE;
            let write_chunk = write / EXTENT_CHUNK_SIZE;
            let read_local = read % EXTENT_CHUNK_SIZE;
            let write_local = write % EXTENT_CHUNK_SIZE;
            let count = (state.chunks[read_chunk].values.len() - read_local)
                .min(EXTENT_CHUNK_SIZE - write_local);
            let source = read_local..read_local + count;
            // Rows ahead of `write` are as they were, so these counts hold.
            if state.chunks[read_chunk].measured == 0 && state.chunks[write_chunk].measured == 0 {
                // One unmeasured row is as good as another.
            } else if read_chunk == write_chunk {
                Rc::make_mut(&mut state.chunks[write_chunk].values)
                    .copy_within(source, write_local);
            } else {
                let (before, after) = state.chunks.split_at_mut(read_chunk);
                Rc::make_mut(&mut before[write_chunk].values)[write_local..write_local + count]
                    .copy_from_slice(&after[0].values[source]);
            }
            read += count;
            write += count;
        }
        state.chunks.truncate(new_len.div_ceil(EXTENT_CHUNK_SIZE));
        if let Some(tail) = state.chunks.last_mut() {
            let final_len = (new_len - 1) % EXTENT_CHUNK_SIZE + 1;
            Rc::make_mut(&mut tail.values).truncate(final_len);
        }
        // Rebuild in canonical chunk order just as the old full copy did.
        // Unchanged chunks with no measurements can reset their sum directly.
        let first_changed = start / EXTENT_CHUNK_SIZE;
        for (index, chunk) in state.chunks.iter_mut().enumerate() {
            if index >= first_changed || chunk.measured != 0 {
                chunk.rebuild();
            } else {
                chunk.measured_sum = 0.;
            }
        }
    }

    /// Moves one row, retaining its measurement. `to` is the destination index
    /// after removing `from`, matching `Vec::remove` then `Vec::insert`.
    pub fn move_item(&self, from: usize, to: usize) -> bool {
        let mut state = self.state.borrow_mut();
        let len = state.len();
        if from >= len || from == to || to >= len {
            return false;
        }
        if let Some(sparse) = &mut state.sparse {
            sparse.remap(len, from.min(to), |item| {
                Some(if item == from {
                    to
                } else if from < item && item <= to {
                    item - 1
                } else if to <= item && item < from {
                    item + 1
                } else {
                    item
                })
            });
            state.revision += 1;
            state.structure_revision += 1;
            return true;
        }
        if state.uniform_chunks {
            state.rotate_uniform_move(from, to);
            state.rebuild_trees();
            state.revision += 1;
            state.structure_revision += 1;
            return true;
        }
        let (chunk, local) = state.locate_in_range(from);
        let value = state.chunks[chunk].values[local];
        state.remove_from_chunks(from, from + 1);
        // The count tree still describes the chunks before the removal.
        let (chunk, local) = state.locate_by_scan(to);
        Rc::make_mut(&mut state.chunks[chunk].values).insert(local, value);
        if state.chunks[chunk].values.len() > EXTENT_CHUNK_SIZE * 2 {
            // Bound chunk size as insertion does.
            let tail = Rc::make_mut(&mut state.chunks[chunk].values).split_off(EXTENT_CHUNK_SIZE);
            let mut next = ExtentChunk {
                values: Rc::new(tail),
                measured_sum: 0.,
                measured: 0,
            };
            next.rebuild();
            state.chunks.insert(chunk + 1, next);
        }
        state.chunks[chunk].rebuild();
        state.rebuild_trees();
        state.revision += 1;
        state.structure_revision += 1;
        true
    }
}

//! Masonry grids: columns of tiles with their own heights. Each tile goes to
//! the column that ends first.
//!
//! [`Placement`] is the geometry, without widgets: where every tile between
//! the first and the last one seen so far is. A tile keeps its column from
//! the moment it is measured, so a tile that grows later moves only its own
//! column. [`MasonryRenderSliver`] feeds it measurements and builds the
//! tiles around the viewport.

use std::{any::Any, collections::VecDeque, ops::Range};

use super::layout::{
    fixed_cache_slots, retain_fixed_cache, set_cached_keep_alive, transfer_keep_alives,
};
use super::*;
use incular_core::finite_non_negative;

/// Edges closer than this are level. It also absorbs the rounding of a
/// measured `f32` extent.
const LEVEL: f64 = 0.01;

/// The least extent assumed of a tile that is not measured.
const MIN_ESTIMATE: f64 = 1.;

/// How many tiles of known extents one layout places at most. Only tiles
/// without an extent come that far, and an endless grid of them has no end.
const MAX_KNOWN_STEP: usize = 100_000;

/// How the tiles of a masonry grid get their main-axis extents.
#[derive(Clone, Default)]
pub(super) struct Masonry {
    /// The extent of a tile by its index and cross-axis extent. Tiles take
    /// their natural extent without it.
    pub(super) extent: Option<Rc<dyn Fn(usize, f32) -> f32>>,
}

impl Masonry {
    pub(super) fn with_extents(extent: impl Fn(usize, f32) -> f32 + 'static) -> Self {
        Self {
            extent: Some(Rc::new(extent)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Tile {
    index: usize,
    start: f64,
}

/// Tiles of one column, in scroll order. A tile ends one spacing before the
/// next one starts.
#[derive(Clone, Debug, Default)]
struct Column {
    tiles: VecDeque<Tile>,
    /// Where the next tile starts.
    next: f64,
}

impl Column {
    fn top(&self) -> f64 {
        self.tiles.front().map_or(self.next, |tile| tile.start)
    }

    /// Where the tile after `position` starts.
    fn following(&self, position: usize) -> f64 {
        self.tiles
            .get(position + 1)
            .map_or(self.next, |tile| tile.start)
    }

    fn position_of(&self, index: usize) -> Option<usize> {
        self.tiles
            .binary_search_by_key(&index, |tile| tile.index)
            .ok()
    }
}

/// The places of a contiguous run of tiles. It grows at both ends: a jump
/// into the middle of a grid starts a new run there.
#[derive(Clone, Debug, Default)]
struct Placement {
    columns: Vec<Column>,
    spacing: f64,
    placed: Range<usize>,
    /// The placed tiles whose extent is final and whose column stays.
    settled: Range<usize>,
    /// Extents measured since the last arrangement.
    measured: FastHashMap<usize, f64>,
    /// Sum and number of the extents that became settled.
    sample: (f64, usize),
    /// The assumed extent of a tile while none is settled.
    estimate: f64,
}

impl Placement {
    fn new(columns: usize, spacing: f64, estimate: f64) -> Self {
        Self {
            columns: vec![Column::default(); columns],
            spacing,
            estimate,
            ..Self::default()
        }
    }

    /// What a tile is taken for until it is measured.
    fn estimated_extent(&self) -> f64 {
        let (sum, count) = self.sample;
        let average = sum / count as f64;
        // Tiles that are empty, such as those that still load, say nothing
        // about the others. A window takes any number of them, so going by
        // them would build the whole grid at once.
        if average >= MIN_ESTIMATE {
            average
        } else {
            self.estimate.max(MIN_ESTIMATE)
        }
    }

    /// The scroll extent that one more tile adds on average.
    fn rate(&self) -> f64 {
        (self.estimated_extent() + self.spacing) / self.columns.len() as f64
    }

    /// Restarts the run at tile `index`, level at `start`.
    fn restart(&mut self, index: usize, start: f64) {
        for column in &mut self.columns {
            column.tiles.clear();
            column.next = start;
        }
        self.placed = index..index;
        self.settled = index..index;
        self.measured.clear();
    }

    fn top(&self) -> f64 {
        self.columns
            .iter()
            .map(Column::top)
            .fold(f64::INFINITY, f64::min)
    }

    /// The trailing edge of the longest column.
    fn bottom(&self) -> f64 {
        let next = self
            .columns
            .iter()
            .filter(|column| !column.tiles.is_empty())
            .map(|column| column.next)
            .fold(f64::NEG_INFINITY, f64::max);
        if next.is_finite() {
            next - self.spacing
        } else {
            self.top()
        }
    }

    fn scroll_extent(&self, count: usize) -> f64 {
        let rest = count.saturating_sub(self.placed.end);
        let extent = if self.placed.is_empty() {
            (count as f64 * self.rate() - self.spacing).max(0.)
        } else {
            self.bottom() + rest as f64 * self.rate()
        };
        extent.min(f64::from(f32::MAX))
    }

    /// Forgets the places given by an estimate.
    fn drop_unsettled(&mut self) {
        let settled = self.settled.clone();
        for column in &mut self.columns {
            while let Some(tile) = column.tiles.back()
                && tile.index >= settled.end
            {
                column.next = tile.start;
                column.tiles.pop_back();
            }
            while column
                .tiles
                .front()
                .is_some_and(|tile| tile.index < settled.start)
            {
                // The last tile to go leaves the column empty at its end.
                column.tiles.pop_front();
            }
        }
        self.placed = settled;
    }

    /// Drops everything from tile `count` on.
    fn truncate(&mut self, count: usize) {
        self.settled.end = self.settled.end.min(count);
        self.settled.start = self.settled.start.min(self.settled.end);
        self.drop_unsettled();
        if self.placed.is_empty() {
            self.restart(0, 0.);
        }
    }

    /// The extent of a tile to place, and whether it is final.
    fn extent_of(&mut self, index: usize, known: Option<&dyn Fn(usize) -> f64>) -> (f64, bool) {
        if let Some(known) = known {
            return (known(index), true);
        }
        match self.measured.get(&index) {
            Some(extent) => (*extent, true),
            None => (self.estimated_extent(), false),
        }
    }

    fn settle(&mut self, index: usize, extent: f64) {
        self.measured.remove(&index);
        self.sample.0 += extent;
        self.sample.1 += 1;
    }

    /// Puts the next tile below the column that ends first.
    fn place_after(&mut self, known: Option<&dyn Fn(usize) -> f64>) {
        let index = self.placed.end;
        let (extent, is_final) = self.extent_of(index, known);
        let shortest = self.shortest_end();
        let spacing = self.spacing;
        let column = self
            .columns
            .iter_mut()
            .find(|column| column.next <= shortest + LEVEL)
            .expect("a grid has columns");
        column.tiles.push_back(Tile {
            index,
            start: column.next,
        });
        column.next += extent + spacing;
        self.placed.end += 1;
        if is_final && self.settled.end == index {
            self.settled.end += 1;
            self.settle(index, extent);
        }
    }

    /// Puts the previous tile above the column that starts last, which is
    /// [`place_after`](Self::place_after) seen from below.
    fn place_before(&mut self) {
        let index = self.placed.start - 1;
        let (extent, is_final) = self.extent_of(index, None);
        let lowest = self.lowest_top();
        let spacing = self.spacing;
        let column = self
            .columns
            .iter_mut()
            .rev()
            .find(|column| column.top() >= lowest - LEVEL)
            .expect("a grid has columns");
        let start = column.top() - spacing - extent;
        column.tiles.push_front(Tile { index, start });
        self.placed.start = index;
        if is_final && self.settled.start == index + 1 {
            self.settled.start = index;
            self.settle(index, extent);
        }
    }

    fn shortest_end(&self) -> f64 {
        self.columns
            .iter()
            .map(|column| column.next)
            .fold(f64::INFINITY, f64::min)
    }

    fn lowest_top(&self) -> f64 {
        self.columns
            .iter()
            .map(Column::top)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    /// Takes a measurement. Returns whether it outdates the arrangement.
    fn measure(&mut self, index: usize, extent: f64) -> bool {
        if !self.placed.contains(&index) {
            return false;
        }
        if !self.settled.contains(&index) {
            return self
                .measured
                .insert(index, extent)
                .is_none_or(|old| (old - extent).abs() > LEVEL);
        }
        let Some((column, position)) = self.columns.iter_mut().find_map(|column| {
            let position = column.position_of(index)?;
            Some((column, position))
        }) else {
            return false;
        };
        let old = column.following(position) - column.tiles[position].start - self.spacing;
        let delta = extent - old;
        if delta.abs() <= LEVEL {
            return false;
        }
        for tile in column.tiles.range_mut(position + 1..) {
            tile.start += delta;
        }
        column.next += delta;
        self.sample.0 += delta;
        true
    }

    /// Chooses the tile to start at for a window far from the run.
    fn seek(&mut self, window: &Range<f64>, count: usize) {
        let start = window.start;
        let index = if start <= 0. {
            0.
        } else if start < self.top() {
            self.placed.start as f64 * start / self.top()
        } else {
            self.placed.end as f64 + (start - self.bottom()) / self.rate()
        };
        let index = (index as usize).min(count.saturating_sub(1));
        self.restart(index, if index == 0 { 0. } else { start });
    }

    /// Places tiles until they cover `window`. Returns the scroll offset
    /// correction that keeps the tile at `offset` still, when the run has to
    /// move to make room for the tiles before it, or to close a gap there.
    fn arrange(
        &mut self,
        window: Range<f64>,
        offset: f64,
        viewport: f64,
        count: usize,
        known: Option<&dyn Fn(usize) -> f64>,
    ) -> Option<f64> {
        self.drop_unsettled();
        if known.is_none()
            && ((self.placed.end < count && window.start > self.bottom() + viewport)
                || (self.placed.start > 0 && window.end < self.top() - viewport))
        {
            self.seek(&window, count);
        }
        self.fill_to(window.end, count, known);
        while self.placed.start > 0 && self.lowest_top() > window.start {
            self.place_before();
        }
        if self.settled.start != self.placed.start || window.start > 0. {
            return None;
        }
        // The window shows the start of the grid, and every tile of the run
        // there has its real extent.
        if self.placed.start > 0 {
            let shift = self.placed.start as f64 * self.rate() - self.top().min(0.);
            for column in &mut self.columns {
                column.next += shift;
                for tile in &mut column.tiles {
                    tile.start += shift;
                }
            }
            return Some(shift);
        }
        if self
            .columns
            .iter()
            .all(|column| column.top().abs() <= LEVEL)
        {
            return None;
        }
        let correction = self.level_start(offset);
        self.fill_to(window.end, count, known);
        Some(correction)
    }

    fn fill_to(&mut self, end: f64, count: usize, known: Option<&dyn Fn(usize) -> f64>) {
        let count = if known.is_some() {
            count.min(self.placed.end.saturating_add(MAX_KNOWN_STEP))
        } else {
            count
        };
        while self.placed.end < count && self.shortest_end() < end {
            self.place_after(known);
        }
    }

    /// Places the run again from tile zero. Tiles that were placed upwards
    /// from the middle leave an uneven top edge, and only now are the real
    /// extents of all of them known.
    fn level_start(&mut self, offset: f64) -> f64 {
        let settled = self.settled.clone();
        self.drop_unsettled();
        let anchor = self.first_after(offset);
        let mut extents = vec![0.; settled.len()];
        for column in &self.columns {
            for (position, tile) in column.tiles.iter().enumerate() {
                extents[tile.index] = column.following(position) - tile.start - self.spacing;
            }
        }
        let sample = self.sample;
        self.restart(0, 0.);
        for _ in settled {
            self.place_after(Some(&|index| extents[index]));
        }
        self.sample = sample;
        let moved = anchor
            .and_then(|anchor| Some(self.start_of(anchor.index)? - anchor.start))
            .unwrap_or(0.);
        moved.max(-offset)
    }

    fn start_of(&self, index: usize) -> Option<f64> {
        self.columns
            .iter()
            .find_map(|column| Some(column.tiles[column.position_of(index)?].start))
    }

    fn edges_of(&self, index: usize) -> Option<(f64, f64)> {
        self.columns.iter().find_map(|column| {
            let position = column.position_of(index)?;
            Some((
                column.tiles[position].start,
                column.following(position) - self.spacing,
            ))
        })
    }

    /// An unseen tile is estimated using the current run, not the whole
    /// content extent divided by its count (which can jump as the end changes).
    fn estimated_edges(&self, index: usize) -> (f64, f64) {
        let start = if index < self.placed.start {
            self.top().max(0.) * index as f64 / self.placed.start as f64
        } else {
            self.shortest_end() + index.saturating_sub(self.placed.end) as f64 * self.rate()
        };
        (start, start + self.estimated_extent())
    }

    /// Unlike a list, the first and last visible tile may surround invisible
    /// ones in shorter columns. Visit only the visible part of each column.
    fn visible_indices(&self, start: f64, end: f64, tolerance: f64) -> Vec<usize> {
        let mut visible = Vec::new();
        for column in &self.columns {
            let first = self.position_after(column, start + tolerance);
            let last = column
                .tiles
                .partition_point(|tile| tile.start < end - tolerance);
            for position in first..last {
                let tile = column.tiles[position];
                let trailing = column.following(position) - self.spacing;
                if trailing - tile.start > tolerance && trailing > start + tolerance {
                    visible.push(tile.index);
                }
            }
        }
        visible.sort_unstable();
        visible
    }

    /// The first tile, by index, that reaches below `offset`.
    fn first_after(&self, offset: f64) -> Option<Tile> {
        self.columns
            .iter()
            .filter_map(|column| {
                column
                    .tiles
                    .get(self.position_after(column, offset))
                    .copied()
            })
            .min_by_key(|tile| tile.index)
    }

    fn position_after(&self, column: &Column, offset: f64) -> usize {
        let position = column.tiles.partition_point(|tile| tile.start <= offset);
        match position.checked_sub(1) {
            Some(last) if column.following(last) - self.spacing > offset => last,
            _ => position,
        }
    }

    /// The tiles to build: those in the window, and the ones placed by an
    /// estimate, whose real extents decide the places of the others.
    fn active(&self, window: Range<f64>) -> Range<usize> {
        let mut active: Option<Range<usize>> = None;
        let mut include = |range: Range<usize>| {
            if !range.is_empty() {
                active = Some(match active.take() {
                    Some(seen) => seen.start.min(range.start)..seen.end.max(range.end),
                    None => range,
                });
            }
        };
        include(self.placed.start..self.settled.start);
        include(self.settled.end..self.placed.end);
        for column in &self.columns {
            let first = self.position_after(column, window.start);
            let end = column.tiles.partition_point(|tile| tile.start < window.end);
            if first < end {
                include(column.tiles[first].index..column.tiles[end - 1].index + 1);
            }
        }
        active.unwrap_or(self.placed.end..self.placed.end)
    }

    /// Column, leading edge and extent of each tile in `range`.
    fn places(&self, range: &Range<usize>) -> Vec<(usize, f64, f64)> {
        let mut places = vec![(0, 0., 0.); range.len()];
        for (number, column) in self.columns.iter().enumerate() {
            let first = column
                .tiles
                .partition_point(|tile| tile.index < range.start);
            for (position, tile) in column.tiles.iter().enumerate().skip(first) {
                if tile.index >= range.end {
                    break;
                }
                let extent = column.following(position) - tile.start - self.spacing;
                places[tile.index - range.start] = (number, tile.start, extent);
            }
        }
        places
    }
}

/// A lazy grid whose tiles keep their own main-axis extents.
pub(super) struct MasonryRenderSliver {
    item_count: usize,
    open_end_lower_bound: Option<usize>,
    delegate: SliverGridDelegate,
    masonry: Masonry,
    builder: LazyBoxBuilder,
    widgets: FastHashMap<usize, Widget>,
    find_child_index: Option<ListIndexLookup>,
    /// The cross-axis geometry the placement was made for. Every tile of
    /// its first row is a column.
    columns: Option<SliverGridRegularTileLayout>,
    placement: Placement,
    /// A tile with a known extent that stays in place while the columns
    /// change.
    held: Option<Tile>,
    /// The tiles of the last layout.
    active: Range<usize>,
    revision: u64,
}

impl MasonryRenderSliver {
    pub(super) fn new(
        item_count: usize,
        unbounded: bool,
        delegate: SliverGridDelegate,
        masonry: Masonry,
        builder: LazyBoxBuilder,
        find_child_index: Option<ListIndexLookup>,
    ) -> Self {
        Self {
            item_count,
            open_end_lower_bound: unbounded.then_some(0),
            delegate,
            masonry,
            builder,
            widgets: FastHashMap::default(),
            find_child_index,
            columns: None,
            placement: Placement::default(),
            held: None,
            active: 0..0,
            revision: 0,
        }
    }

    /// Takes over the places of the tiles when the grid is rebuilt.
    pub(super) fn adopt(&mut self, retained: &mut Self, probes: &mut u64) {
        transfer_keep_alives(
            &retained.widgets,
            &mut self.widgets,
            self.item_count,
            |index| self.builder.build(index),
            self.find_child_index.as_ref(),
            probes,
        );
        self.revision = retained.revision.wrapping_add(1);
        // Known extents are as cheap to ask for again, and may be others now.
        if self.masonry.extent.is_some() || retained.masonry.extent.is_some() {
            return;
        }
        // At the start of a grid, other tiles get a fresh arrangement. Places
        // made for the old ones would leave its columns uneven. Further down
        // the columns stay, and what is on screen with them.
        let at_start = retained.active.start == 0;
        if at_start && (self.item_count != retained.item_count || self.keys_changed(retained)) {
            return;
        }
        self.columns = retained.columns;
        self.placement = std::mem::take(&mut retained.placement);
        self.placement.truncate(self.item_count);
        self.active = retained.active.clone();
    }

    fn keys_changed(&mut self, retained: &Self) -> bool {
        let first = retained.active.start;
        retained.widgets.get(&first).is_some_and(|old| {
            old.key().is_some()
                && first < self.item_count
                && self
                    .child_widget(first)
                    .is_some_and(|new| new.key() != old.key())
        })
    }

    fn child_widget(&mut self, index: usize) -> Option<Widget> {
        if let Some(widget) = self.widgets.get(&index) {
            return Some(widget.clone());
        }
        let widget = self.builder.build(index)?;
        self.widgets.insert(index, widget.clone());
        Some(widget)
    }

    /// Starts over when the columns changed, at the first visible tile.
    fn resolve_columns(&mut self, constraints: SliverConstraints) -> SliverGridRegularTileLayout {
        let columns = self.delegate.get_layout(constraints);
        if self.columns != Some(columns) {
            let offset = f64::from(constraints.scroll_offset);
            let anchor = self
                .columns
                .and_then(|_| self.placement.first_after(offset))
                .filter(|tile| tile.start > f64::from(constraints.viewport_main_axis_extent));
            self.placement = Placement::new(
                columns.cross_axis_count(),
                f64::from(self.delegate.resolved_main_axis_spacing()),
                f64::from(columns.geometry_for_child_index(0).main_axis_extent),
            );
            if self.masonry.extent.is_some() {
                self.held = anchor;
            } else if let Some(anchor) = anchor {
                self.placement.restart(anchor.index, anchor.start);
            }
            self.columns = Some(columns);
        }
        columns
    }

    /// Places and builds the tiles of the window. `Err` is a scroll offset
    /// correction.
    fn arrange(
        &mut self,
        constraints: SliverConstraints,
        cross_extent: f32,
    ) -> Result<Range<usize>, f64> {
        let offset = f64::from(constraints.scroll_offset);
        let start = (offset + f64::from(constraints.cache_origin)).max(0.);
        let window = start..start + f64::from(constraints.remaining_cache_extent.max(0.));
        if window.is_empty() {
            return Ok(self.placement.placed.end..self.placement.placed.end);
        }
        let extent = self.masonry.extent.clone();
        let known = extent.as_deref().map(|extent| {
            move |index: usize| f64::from(finite_non_negative(extent(index, cross_extent)))
        });
        let known = known.as_ref().map(|known| known as &dyn Fn(usize) -> f64);
        if let Some(held) = self.held.take()
            && held.index < self.item_count
        {
            while self.placement.placed.end <= held.index {
                self.placement.place_after(known);
            }
            let start = self.placement.start_of(held.index).unwrap_or(held.start);
            if (start - held.start).abs() > LEVEL {
                return Err(start - held.start);
            }
        }
        loop {
            if let Some(correction) = self.placement.arrange(
                window.clone(),
                offset,
                f64::from(constraints.viewport_main_axis_extent),
                self.item_count,
                known,
            ) && correction.abs() > LEVEL
            {
                return Err(correction);
            }
            let range = self.placement.active(window.clone());
            let Some(end) = self
                .builder
                .materialize_until_end(range.clone(), &mut self.widgets)
            else {
                if let Some(known) = &mut self.open_end_lower_bound {
                    *known = (*known).max(range.end);
                }
                return Ok(range);
            };
            self.item_count = match self.open_end_lower_bound.take() {
                Some(known) if end == range.start => {
                    self.builder
                        .resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                }
                _ => end,
            };
            self.placement.truncate(self.item_count);
        }
    }
}

impl super::SliverItemExtents for MasonryRenderSliver {
    fn slot_count(&self) -> usize {
        self.item_count
    }

    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)> {
        let (leading, trailing) = self.precise_slot_edges(slot, constraints)?;
        Some((leading as f32, trailing as f32))
    }

    fn precise_slot_edges(
        &mut self,
        slot: usize,
        constraints: SliverConstraints,
    ) -> Option<(f64, f64)> {
        if slot >= self.item_count {
            return None;
        }
        self.resolve_columns(constraints);
        let (leading, trailing) = self
            .placement
            .edges_of(slot)
            .unwrap_or_else(|| self.placement.estimated_edges(slot));
        Some((leading, trailing))
    }

    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize> {
        let slots = self
            .sparse_slots_between(f64::from(start), f64::from(end), constraints)
            .unwrap_or_default();
        match (slots.first(), slots.last()) {
            (Some(first), Some(last)) => *first..last.saturating_add(1),
            _ => 0..0,
        }
    }

    fn has_sparse_visibility(&self) -> bool {
        true
    }

    fn sparse_slots_between(
        &mut self,
        start: f64,
        end: f64,
        _constraints: SliverConstraints,
    ) -> Option<Vec<usize>> {
        // Subtracting the f64 viewport origin is precise even far down a
        // grid. Only absorb arithmetic roundoff, not subpixel tile extents.
        let tolerance = f64::EPSILON * end.abs().max(1.) * 8.;
        Some(self.placement.visible_indices(start, end, tolerance))
    }

    fn target_ready(&self, slot: usize) -> bool {
        self.masonry.extent.is_none() || self.placement.settled.contains(&slot)
    }

    fn seek_slot(&mut self, slot: usize, constraints: SliverConstraints) {
        let columns = self.resolve_columns(constraints);
        self.held = None;
        // An optional builder may end before its declared upper bound. Probe
        // the target only; a missing target discovers the end logarithmically.
        if let Some(end) = self
            .builder
            .materialize_until_end(slot..slot + 1, &mut self.widgets)
        {
            self.item_count = self.builder.resolve_contiguous_end(
                self.open_end_lower_bound.take().unwrap_or(0).min(end),
                end,
                &mut self.widgets,
            );
            self.placement.truncate(self.item_count);
        }
        if self.item_count == 0 {
            return;
        }
        let slot = slot.min(self.item_count - 1);
        if self.placement.settled.contains(&slot) {
            return;
        }
        if let Some(extent) = self.masonry.extent.as_ref() {
            // Known extents require the exact shortest-column prefix, but
            // measuring that prefix invokes no child widget builders.
            let cross = columns.geometry_for_child_index(0).cross_axis_extent;
            let known = |index| f64::from(finite_non_negative(extent(index, cross)));
            let end = slot
                .saturating_add(1)
                .min(self.placement.placed.end.saturating_add(MAX_KNOWN_STEP));
            while self.placement.placed.end < end {
                self.placement.place_after(Some(&known));
            }
        } else {
            let (start, _) = self
                .placement
                .edges_of(slot)
                .unwrap_or_else(|| self.placement.estimated_edges(slot));
            let start = if slot == 0 { 0. } else { start.max(0.) };
            self.placement.restart(slot, start);
        }
    }

    fn hold_slot(&mut self, slot: usize, constraints: SliverConstraints) {
        if !self.placement.settled.contains(&slot) {
            self.seek_slot(slot, constraints);
        }
    }
}

impl RenderSliver for MasonryRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let columns = self.resolve_columns(constraints);
        let cross_extent = columns.geometry_for_child_index(0).cross_axis_extent;
        let active = match self.arrange(constraints, cross_extent) {
            Ok(active) => active,
            Err(correction) => {
                return SliverLayout::empty(SliverGeometry {
                    scroll_offset_correction: Some(correction as f32),
                    ..SliverGeometry::ZERO
                });
            }
        };
        let parked = retain_fixed_cache(&mut self.widgets, &active, self.item_count);
        let places = self.placement.places(&active);
        let known = self.masonry.extent.is_some();
        let children = fixed_cache_slots(active.clone(), &parked)
            .filter_map(|(index, placement)| {
                let (column, start, extent) = index
                    .checked_sub(active.start)
                    .and_then(|slot| places.get(slot).copied())
                    .unwrap_or_default();
                let widget = self.child_widget(index)?;
                Some(SliverChildLayout {
                    id: SliverChildId::list_item(index),
                    semantic_index: widget.semantic_index().or(Some(index)),
                    widget,
                    offset: start,
                    cross_offset: columns.geometry_for_child_index(column).cross_axis_offset,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        cross_extent,
                        known.then_some(extent as f32),
                    ),
                    extent: extent as f32,
                    placement,
                })
            })
            .collect();
        self.active = active;
        let mut geometry = SliverGeometry::from_scroll_extent(
            constraints,
            self.placement.scroll_extent(self.item_count) as f32,
        );
        geometry.has_visual_overflow |= constraints.overlap != 0.;
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: 0.,
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        let Some(index) = child.item_index() else {
            return false;
        };
        let changed = self.masonry.extent.is_none()
            && extent.is_finite()
            && extent >= 0.
            && self.placement.measure(index, f64::from(extent));
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        _grid_tile: Option<usize>,
        source: SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        child.item_index().is_some_and(|index| {
            set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
        })
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn child_count(&self) -> Option<usize> {
        self.open_end_lower_bound
            .is_none()
            .then_some(self.item_count)
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

//! Where every group and divider of a layout goes in a given size, and which
//! drop zone a point is in. Nothing here touches widgets.

use std::hash::Hash;

use incular_config::Axis;
use incular_core::{Offset, Rect, Size};

use super::layout::{DockLayout, DockNode, DockNodeKind, DockSide, DropZone};

/// How near the area's own edge a pointer docks along that whole edge.
const EDGE_BAND: f32 = 14.;
/// The part of a pane, from each side, that splits it when a tab drops there.
const SIDE_PART: f32 = 0.28;
/// How much of the area a pane docked along its edge takes. The model uses
/// the same share.
const EDGE_SHARE: f32 = 0.25;

/// A group of tabs in area coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GroupBox<K> {
    pub path: Vec<usize>,
    pub panes: Vec<K>,
    pub active: usize,
    pub strip: Rect,
    pub body: Rect,
}

impl<K> GroupBox<K> {
    pub fn active_pane(&self) -> &K {
        &self.panes[self.active]
    }

    pub fn rect(&self) -> Rect {
        let size = Size::new(
            self.strip.size.width,
            self.strip.size.height + self.body.size.height,
        );
        Rect::from_origin_size(self.strip.origin, size)
    }
}

/// The line between two parts of a split.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Divider {
    /// The split it is in.
    pub split: Vec<usize>,
    /// It is between the parts at `index` and `index + 1`.
    pub index: usize,
    /// The direction the split's parts follow each other in.
    pub axis: Axis,
    pub rect: Rect,
    /// The current extents of all parts of the split.
    pub extents: Vec<f32>,
    /// The smallest extents of the two parts beside it.
    pub minimums: [f32; 2],
}

impl Divider {
    /// The split's extents after moving this divider by `delta`, which stops
    /// where one of the two parts reaches its smallest extent.
    pub fn moved(&self, delta: f32) -> Vec<f32> {
        let [before, after] = [self.extents[self.index], self.extents[self.index + 1]];
        let [min_before, min_after] = self.minimums;
        let lowest = (min_before - before).min(0.);
        let highest = (after - min_after).max(0.);
        self.with_first(before + delta.clamp(lowest, highest))
    }

    /// The extents with the two parts beside it equal, as far as both can be.
    pub fn evened(&self) -> Vec<f32> {
        let half = (self.extents[self.index] + self.extents[self.index + 1]) / 2.;
        self.moved(half - self.extents[self.index])
    }

    fn with_first(&self, first: f32) -> Vec<f32> {
        let mut extents = self.extents.clone();
        let both = extents[self.index] + extents[self.index + 1];
        extents[self.index] = first;
        extents[self.index + 1] = both - first;
        extents
    }

    /// How far along the room of its two parts the divider is, from 0 to 1.
    pub fn position(&self) -> f32 {
        let before = self.extents[self.index];
        before / (before + self.extents[self.index + 1]).max(f32::MIN_POSITIVE)
    }
}

/// The measurements a layout is solved with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    pub tab_height: f32,
    pub divider: f32,
}

/// A solved layout.
#[derive(Clone, Debug)]
pub(super) struct Geometry<K> {
    pub size: Size,
    pub groups: Vec<GroupBox<K>>,
    pub dividers: Vec<Divider>,
}

impl<K> Default for Geometry<K> {
    fn default() -> Self {
        Self {
            size: Size::ZERO,
            groups: Vec::new(),
            dividers: Vec::new(),
        }
    }
}

struct Solver<'a, K> {
    metrics: Metrics,
    minimum: &'a dyn Fn(&K) -> Size,
    groups: Vec<GroupBox<K>>,
    dividers: Vec<Divider>,
}

impl<K: Clone + Eq + Hash> Geometry<K> {
    /// `minimum` is the smallest content of each pane.
    pub fn solve(
        layout: &DockLayout<K>,
        size: Size,
        metrics: Metrics,
        minimum: &dyn Fn(&K) -> Size,
    ) -> Self {
        let mut solver = Solver {
            metrics,
            minimum,
            groups: Vec::new(),
            dividers: Vec::new(),
        };
        if let Some(root) = layout.root() {
            let area = Rect::from_origin_size(Offset::ZERO, size);
            solver.place(root, area, &mut Vec::new());
        }
        Self {
            size,
            groups: solver.groups,
            dividers: solver.dividers,
        }
    }

    pub fn group_of(&self, pane: &K) -> Option<&GroupBox<K>> {
        self.groups.iter().find(|group| group.panes.contains(pane))
    }

    /// Where a pane goes if it drops at `point`, and what to highlight.
    /// `tab_at` turns a group and a distance along its strip into the index
    /// of a new tab and the place of its left edge. `None` outside the area.
    pub fn zone_at(
        &self,
        point: Offset,
        tab_at: impl Fn(&GroupBox<K>, f32) -> (usize, f32),
    ) -> Option<(DropZone<K>, Rect)> {
        let Size { width, height } = self.size;
        let area = Rect::from_origin_size(Offset::ZERO, self.size);
        if !area.contains(point) {
            return None;
        }
        if self.groups.is_empty() {
            return Some((DropZone::Edge(DockSide::Left), area));
        }
        // The strips along the top edge are for tabs first.
        if let Some(group) = self.groups.iter().find(|group| group.strip.contains(point)) {
            let (index, x) = tab_at(group, point.x - group.strip.origin.x);
            let x = (group.strip.origin.x + x - 1.5).clamp(0., (width - 3.).max(0.));
            let mark = Rect::from_origin_size(
                Offset::new(x, group.strip.origin.y),
                Size::new(3., group.strip.size.height),
            );
            return Some((DropZone::TabAt(group.active_pane().clone(), index), mark));
        }
        let edges = [
            (DockSide::Left, point.x),
            (DockSide::Right, width - point.x),
            (DockSide::Top, point.y),
            (DockSide::Bottom, height - point.y),
        ];
        // One group fills the area, so its own sides already are the edges.
        if self.groups.len() > 1
            && let Some((side, _)) = nearest(edges).filter(|(_, distance)| *distance < EDGE_BAND)
        {
            return Some((DropZone::Edge(side), part(area, side, EDGE_SHARE)));
        }
        let group = self
            .groups
            .iter()
            .find(|group| group.body.contains(point))
            // A point on a divider belongs to the group before it.
            .or_else(|| {
                let slack = self.dividers.iter().map(|divider| divider.rect);
                let on = slack.into_iter().find(|rect| rect.contains(point))?;
                let before = on.origin - Offset::new(1., 1.);
                self.groups.iter().find(|group| {
                    group.rect().contains(before)
                        || group.rect().contains(Offset::new(point.x, before.y))
                        || group.rect().contains(Offset::new(before.x, point.y))
                })
            })?;
        let body = group.body;
        let (x, y) = (
            (point.x - body.origin.x) / body.size.width.max(1.),
            (point.y - body.origin.y) / body.size.height.max(1.),
        );
        let sides = [
            (DockSide::Left, x),
            (DockSide::Right, 1. - x),
            (DockSide::Top, y),
            (DockSide::Bottom, 1. - y),
        ];
        let target = group.active_pane().clone();
        Some(
            match nearest(sides).filter(|(_, distance)| *distance < SIDE_PART) {
                Some((side, _)) => (
                    DropZone::Beside(target, side),
                    part(group.rect(), side, 0.5),
                ),
                None => (DropZone::Tab(target), body),
            },
        )
    }

    /// The nearest group on one side of the group that holds `pane`.
    pub fn neighbour(&self, pane: &K, side: DockSide) -> Option<&GroupBox<K>> {
        let from = self.group_of(pane)?;
        let rect = from.rect();
        let span = |rect: Rect, axis: Axis| match axis {
            Axis::Horizontal => (rect.origin.x, rect.origin.x + rect.size.width),
            Axis::Vertical => (rect.origin.y, rect.origin.y + rect.size.height),
        };
        let across = match side.axis() {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        };
        self.groups
            .iter()
            .filter(|group| group.path != from.path)
            .filter_map(|group| {
                let (low, high) = span(rect, side.axis());
                let (other_low, other_high) = span(group.rect(), side.axis());
                let gap = if side.is_leading() {
                    low - other_high
                } else {
                    other_low - high
                };
                let (a, b) = (span(rect, across), span(group.rect(), across));
                let overlap = a.1.min(b.1) - a.0.max(b.0);
                (gap >= -0.5 && overlap > 0.5).then_some((group, gap, overlap))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))
            .map(|(group, ..)| group)
    }
}

fn nearest(sides: [(DockSide, f32); 4]) -> Option<(DockSide, f32)> {
    sides.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The part of `rect` along one of its sides.
fn part(rect: Rect, side: DockSide, share: f32) -> Rect {
    let Rect { mut origin, size } = rect;
    let taken = match side.axis() {
        Axis::Horizontal => Size::new(size.width * share, size.height),
        Axis::Vertical => Size::new(size.width, size.height * share),
    };
    if !side.is_leading() {
        origin.x += size.width - taken.width;
        origin.y += size.height - taken.height;
    }
    Rect::from_origin_size(origin, taken)
}

impl<K: Clone> Solver<'_, K> {
    fn minimum(&self, node: &DockNode<K>) -> Size {
        match node.kind() {
            DockNodeKind::Tabs { panes, .. } => {
                let content = panes.iter().map(self.minimum).fold(Size::ZERO, |a, b| {
                    Size::new(a.width.max(b.width), a.height.max(b.height))
                });
                Size::new(content.width, content.height + self.metrics.tab_height)
            }
            DockNodeKind::Split { axis, children } => {
                let gaps = self.metrics.divider * (children.len() - 1) as f32;
                let sizes = children.iter().map(|child| self.minimum(child));
                match axis {
                    Axis::Horizontal => sizes.fold(Size::new(gaps, 0.), |a, b| {
                        Size::new(a.width + b.width, a.height.max(b.height))
                    }),
                    Axis::Vertical => sizes.fold(Size::new(0., gaps), |a, b| {
                        Size::new(a.width.max(b.width), a.height + b.height)
                    }),
                }
            }
        }
    }

    fn place(&mut self, node: &DockNode<K>, rect: Rect, path: &mut Vec<usize>) {
        match node.kind() {
            DockNodeKind::Tabs { panes, active } => {
                let tabs = self.metrics.tab_height.min(rect.size.height);
                let below = Offset::new(rect.origin.x, rect.origin.y + tabs);
                self.groups.push(GroupBox {
                    path: path.clone(),
                    panes: panes.clone(),
                    active: *active,
                    strip: Rect::from_origin_size(rect.origin, Size::new(rect.size.width, tabs)),
                    body: Rect::from_origin_size(
                        below,
                        Size::new(rect.size.width, rect.size.height - tabs),
                    ),
                });
            }
            DockNodeKind::Split { axis, children } => {
                let along = |size: Size| match axis {
                    Axis::Horizontal => size.width,
                    Axis::Vertical => size.height,
                };
                let gap = self.metrics.divider;
                let room = (along(rect.size) - gap * (children.len() - 1) as f32).max(0.);
                let minimums: Vec<f32> = children
                    .iter()
                    .map(|child| along(self.minimum(child)))
                    .collect();
                let shares: Vec<f32> = children.iter().map(DockNode::share).collect();
                let extents = distribute(room, &shares, &minimums);
                let mut at = 0.;
                for (index, child) in children.iter().enumerate() {
                    let extent = extents[index];
                    let slice = |at: f32, extent: f32| match axis {
                        Axis::Horizontal => Rect::from_origin_size(
                            Offset::new(rect.origin.x + at, rect.origin.y),
                            Size::new(extent, rect.size.height),
                        ),
                        Axis::Vertical => Rect::from_origin_size(
                            Offset::new(rect.origin.x, rect.origin.y + at),
                            Size::new(rect.size.width, extent),
                        ),
                    };
                    path.push(index);
                    self.place(child, slice(at, extent), path);
                    path.pop();
                    at += extent;
                    if index + 1 < children.len() {
                        self.dividers.push(Divider {
                            split: path.clone(),
                            index,
                            axis: *axis,
                            rect: slice(at, gap),
                            extents: extents.clone(),
                            minimums: [minimums[index], minimums[index + 1]],
                        });
                        at += gap;
                    }
                }
            }
        }
    }
}

/// Divides `room` by share, but gives every part its minimum. When the
/// minimums themselves do not fit, they shrink together.
fn distribute(room: f32, shares: &[f32], minimums: &[f32]) -> Vec<f32> {
    let needed: f32 = minimums.iter().sum();
    if needed >= room {
        let scale = if needed > 0. { room / needed } else { 0. };
        return minimums.iter().map(|minimum| minimum * scale).collect();
    }
    let mut held = vec![false; shares.len()];
    loop {
        let (mut free, mut total) = (room, 0.);
        for (index, held) in held.iter().enumerate() {
            if *held {
                free -= minimums[index];
            } else {
                total += shares[index];
            }
        }
        let extent = |index: usize| free * shares[index] / total;
        let short = (0..shares.len()).find(|&i| !held[i] && extent(i) < minimums[i]);
        match short {
            Some(index) => held[index] = true,
            None => {
                return (0..shares.len())
                    .map(|i| if held[i] { minimums[i] } else { extent(i) })
                    .collect();
            }
        }
    }
}

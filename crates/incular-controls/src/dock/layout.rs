//! The arrangement of docked panes as plain data.

use std::{collections::HashSet, hash::Hash};

use incular_config::Axis;
use incular_core::Rect;

/// Why a pane could not be docked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DockError {
    /// The target names a pane that is not docked: it is closed or floating.
    #[error("the pane to dock beside is not docked")]
    TargetNotDocked,
    /// A floating rectangle needs a finite origin and a positive size.
    #[error("a floating pane needs a finite place and a positive size")]
    InvalidRect,
}

/// One side of a pane, or of the whole area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockSide {
    Left,
    Right,
    Top,
    Bottom,
}

impl DockSide {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    /// The direction a split grows in to reach this side.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Top | Self::Bottom => Axis::Vertical,
        }
    }

    /// Whether this side comes first along its axis.
    #[must_use]
    pub const fn is_leading(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

/// Where a pane goes. Panes name each other, so a target stays right when
/// the layout around it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropZone<K> {
    /// A tab at the end of the group that holds this pane.
    Tab(K),
    /// A tab at an index of the group that holds this pane, counted without
    /// the pane that moves. A larger index means the end.
    TabAt(K, usize),
    /// A new group on one side of the group that holds this pane.
    Beside(K, DockSide),
    /// A new group along one side of the whole area.
    Edge(DockSide),
    /// A window of its own at this place, in the area's coordinates.
    Float(Rect),
}

/// What a [`DockNode`] shows.
#[derive(Clone, Debug, PartialEq)]
pub enum DockNodeKind<K> {
    /// Panes that share one place, with a tab for each.
    Tabs { panes: Vec<K>, active: usize },
    /// Nodes in a row or a column.
    Split {
        axis: Axis,
        children: Vec<DockNode<K>>,
    },
}

/// A part of a layout: a group of tabs, or a row or column of other parts.
#[derive(Clone, Debug, PartialEq)]
pub struct DockNode<K> {
    weight: f32,
    kind: DockNodeKind<K>,
}

impl<K> DockNode<K> {
    /// A group with one pane.
    #[must_use]
    pub fn pane(pane: K) -> Self {
        Self::tabs([pane])
    }

    /// A group of panes behind tabs. The first one shows.
    #[must_use]
    pub fn tabs(panes: impl IntoIterator<Item = K>) -> Self {
        Self {
            weight: 1.,
            kind: DockNodeKind::Tabs {
                panes: panes.into_iter().collect(),
                active: 0,
            },
        }
    }

    /// Parts from left to right.
    #[must_use]
    pub fn row(children: impl IntoIterator<Item = Self>) -> Self {
        Self::split(Axis::Horizontal, children)
    }

    /// Parts from top to bottom.
    #[must_use]
    pub fn column(children: impl IntoIterator<Item = Self>) -> Self {
        Self::split(Axis::Vertical, children)
    }

    pub(super) fn split(axis: Axis, children: impl IntoIterator<Item = Self>) -> Self {
        Self {
            weight: 1.,
            kind: DockNodeKind::Split {
                axis,
                children: children.into_iter().collect(),
            },
        }
    }

    /// This part's share of its row or column, against its siblings' shares.
    /// Every part starts at 1.
    #[must_use]
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = usable_weight(weight);
        self
    }

    /// Shows the tab at `index`. Only a group of tabs has one.
    #[must_use]
    pub fn active(mut self, index: usize) -> Self {
        if let DockNodeKind::Tabs { active, .. } = &mut self.kind {
            *active = index;
        }
        self
    }

    /// The part's share: the shares in one row or column add up to 1.
    #[must_use]
    pub const fn share(&self) -> f32 {
        self.weight
    }

    #[must_use]
    pub const fn kind(&self) -> &DockNodeKind<K> {
        &self.kind
    }

    /// Every pane in this part, in reading order.
    pub fn panes(&self) -> impl Iterator<Item = &K> {
        let mut found = Vec::new();
        self.collect(&mut found);
        found.into_iter()
    }

    fn collect<'a>(&'a self, found: &mut Vec<&'a K>) {
        match &self.kind {
            DockNodeKind::Tabs { panes, .. } => found.extend(panes),
            DockNodeKind::Split { children, .. } => {
                for child in children {
                    child.collect(found);
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        match &self.kind {
            DockNodeKind::Tabs { panes, .. } => panes.is_empty(),
            DockNodeKind::Split { children, .. } => children.is_empty(),
        }
    }

    /// Keeps the panes `keep` accepts.
    fn retain(&mut self, keep: &mut impl FnMut(&K) -> bool) {
        match &mut self.kind {
            DockNodeKind::Tabs { panes, active } => {
                let mut index = 0;
                let shown = *active;
                panes.retain(|pane| {
                    let kept = keep(pane);
                    if !kept && index < shown {
                        *active -= 1;
                    }
                    index += 1;
                    kept
                });
            }
            DockNodeKind::Split { children, .. } => {
                for child in children {
                    child.retain(keep);
                }
            }
        }
    }

    /// Drops empty parts, unwraps splits of one, merges a row in a row and a
    /// column in a column, and makes the shares add up to 1.
    fn normalize(&mut self) {
        match &mut self.kind {
            DockNodeKind::Tabs { panes, active } => {
                *active = (*active).min(panes.len().saturating_sub(1));
            }
            DockNodeKind::Split { axis, children } => {
                let mut flat = Vec::with_capacity(children.len());
                for mut child in children.drain(..) {
                    child.normalize();
                    if child.is_empty() {
                        continue;
                    }
                    let share = child.weight;
                    match child.kind {
                        DockNodeKind::Split {
                            axis: inner,
                            children,
                        } if inner == *axis => {
                            flat.extend(children.into_iter().map(|mut nested| {
                                nested.weight *= share;
                                nested
                            }));
                        }
                        kind => flat.push(Self {
                            weight: share,
                            kind,
                        }),
                    }
                }
                let total: f32 = flat.iter().map(|child| child.weight).sum();
                for child in &mut flat {
                    child.weight = usable_weight(child.weight / total);
                }
                *children = flat;
            }
        }
        if let DockNodeKind::Split { children, .. } = &mut self.kind
            && children.len() == 1
        {
            self.kind = children.remove(0).kind;
        }
    }

    pub(super) fn at(&self, path: &[usize]) -> Option<&Self> {
        path.iter().try_fold(self, |node, &index| match &node.kind {
            DockNodeKind::Split { children, .. } => children.get(index),
            DockNodeKind::Tabs { .. } => None,
        })
    }

    pub(super) fn at_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        path.iter()
            .try_fold(self, |node, &index| match &mut node.kind {
                DockNodeKind::Split { children, .. } => children.get_mut(index),
                DockNodeKind::Tabs { .. } => None,
            })
    }
}

fn usable_weight(weight: f32) -> f32 {
    if weight.is_finite() && weight > 0. {
        weight.clamp(1e-4, 1e4)
    } else {
        1e-4
    }
}

/// A pane outside the split area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingPane<K> {
    pub pane: K,
    /// Its place in the coordinates of the dock area. It may lie outside.
    pub rect: Rect,
}

/// Where every open pane is. This is plain data: compare it, save it with
/// `to_string` and read it back with [`DockLayout::parse`].
///
/// A layout is always in its simplest form. It has no empty groups, no split
/// with one part and no row directly inside a row, and a pane is in it at
/// most once.
#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout<K> {
    root: Option<DockNode<K>>,
    floating: Vec<FloatingPane<K>>,
}

impl<K> Default for DockLayout<K> {
    fn default() -> Self {
        Self {
            root: None,
            floating: Vec::new(),
        }
    }
}

/// Where a pane was before it left the split area.
#[derive(Clone, Debug)]
pub(super) enum Place<K> {
    Tab {
        siblings: Vec<K>,
        index: usize,
    },
    Beside {
        neighbours: Vec<K>,
        side: DockSide,
        share: f32,
    },
}

/// What a new group takes its room from.
#[derive(Clone, Copy)]
enum Share {
    /// The part it goes beside.
    OfPart(f32),
    /// Every part of the row or column it joins.
    OfSplit(f32),
}

impl<K: Clone + Eq + Hash> DockLayout<K> {
    /// A layout of `root`. A pane named twice stays at its first place.
    #[must_use]
    pub fn new(root: DockNode<K>) -> Self {
        Self::from_parts(Some(root), Vec::new())
    }

    /// Adds a pane in a window of its own, at a place in the coordinates of
    /// the dock area. Does nothing if the pane is already in the layout or
    /// the rectangle is not usable.
    #[must_use]
    pub fn with_floating(mut self, pane: K, rect: Rect) -> Self {
        self.floating.push(FloatingPane { pane, rect });
        Self::from_parts(self.root, self.floating)
    }

    pub(super) fn from_parts(root: Option<DockNode<K>>, floating: Vec<FloatingPane<K>>) -> Self {
        let mut seen = HashSet::new();
        let mut layout = Self { root, floating };
        if let Some(root) = &mut layout.root {
            root.retain(&mut |pane| seen.insert(pane.clone()));
        }
        layout
            .floating
            .retain(|entry| usable_rect(entry.rect) && seen.insert(entry.pane.clone()));
        layout.normalize();
        layout
    }

    fn normalize(&mut self) {
        if let Some(root) = &mut self.root {
            root.normalize();
            root.weight = 1.;
            if root.is_empty() {
                self.root = None;
            }
        }
    }

    /// The split area, or `None` when nothing is docked.
    #[must_use]
    pub const fn root(&self) -> Option<&DockNode<K>> {
        self.root.as_ref()
    }

    /// The panes outside the split area, the front one last.
    #[must_use]
    pub fn floating(&self) -> &[FloatingPane<K>] {
        &self.floating
    }

    /// Every open pane: the docked ones in reading order, then the others.
    pub fn panes(&self) -> impl Iterator<Item = &K> {
        self.root
            .iter()
            .flat_map(DockNode::panes)
            .chain(self.floating.iter().map(|entry| &entry.pane))
    }

    #[must_use]
    pub fn contains(&self, pane: &K) -> bool {
        self.panes().any(|open| open == pane)
    }

    #[must_use]
    pub fn is_floating(&self, pane: &K) -> bool {
        self.floating.iter().any(|entry| &entry.pane == pane)
    }

    /// Whether the pane is the visible one of its group, or floats.
    #[must_use]
    pub fn is_showing(&self, pane: &K) -> bool {
        self.group(pane)
            .is_some_and(|(panes, active)| &panes[active] == pane)
            || self.is_floating(pane)
    }

    /// The tabs of the group that holds a docked pane, and which one shows.
    #[must_use]
    pub fn group(&self, pane: &K) -> Option<(&[K], usize)> {
        match &self.root.as_ref()?.at(&self.path(pane)?)?.kind {
            DockNodeKind::Tabs { panes, active } => Some((panes, *active)),
            DockNodeKind::Split { .. } => None,
        }
    }

    /// Shows a pane's tab, or brings it to the front if it floats. Returns
    /// whether the pane is open.
    pub fn activate(&mut self, pane: &K) -> bool {
        if let Some(index) = self.floating.iter().position(|entry| &entry.pane == pane) {
            let entry = self.floating.remove(index);
            self.floating.push(entry);
            return true;
        }
        let Some(DockNodeKind::Tabs { panes, active }) = self.group_mut(pane) else {
            return false;
        };
        let index = panes.iter().position(|open| open == pane);
        *active = index.expect("the group was found by this pane");
        true
    }

    /// Takes a pane out of the layout. Returns whether it was open.
    pub fn close(&mut self, pane: &K) -> bool {
        self.remove(pane).is_some()
    }

    /// Opens a pane at a place, or moves it there, and shows it.
    ///
    /// Naming the moving pane itself as the target means its own group, so a
    /// pane can be split off from its neighbours. If it is alone there,
    /// nothing changes.
    ///
    /// # Errors
    /// The target pane is not docked, or the rectangle to float at is not
    /// usable. The layout is unchanged then.
    pub fn dock(&mut self, pane: K, zone: DropZone<K>) -> Result<(), DockError> {
        // A pane cannot anchor its own move: a neighbour in its group does.
        let anchor = |target: &K| -> Result<Option<K>, DockError> {
            let (panes, _) = self.group(target).ok_or(DockError::TargetNotDocked)?;
            Ok(if target == &pane {
                panes.iter().find(|other| *other != target).cloned()
            } else {
                Some(target.clone())
            })
        };
        let resolved = match zone {
            DropZone::Tab(target) => anchor(&target)?.map(DropZone::Tab),
            DropZone::TabAt(target, index) => {
                anchor(&target)?.map(|target| DropZone::TabAt(target, index))
            }
            DropZone::Beside(target, side) => {
                anchor(&target)?.map(|target| DropZone::Beside(target, side))
            }
            DropZone::Float(rect) if !usable_rect(rect) => return Err(DockError::InvalidRect),
            other => Some(other),
        };
        let Some(zone) = resolved else {
            return Ok(());
        };
        self.remove(&pane);
        match zone {
            DropZone::Tab(target) => self.insert_tab(&target, usize::MAX, pane),
            DropZone::TabAt(target, index) => self.insert_tab(&target, index, pane),
            DropZone::Beside(target, side) => {
                let path = self.path(&target).expect("the target is docked");
                self.insert_beside(&path, side, pane, Share::OfPart(0.5));
            }
            DropZone::Edge(side) => self.insert_beside(&[], side, pane, Share::OfPart(0.25)),
            DropZone::Float(rect) => self.floating.push(FloatingPane { pane, rect }),
        }
        Ok(())
    }

    /// Moves a floating pane. Returns whether it floats.
    pub(super) fn set_floating_rect(&mut self, pane: &K, rect: Rect) -> bool {
        let entry = self.floating.iter_mut().find(|entry| &entry.pane == pane);
        entry
            .filter(|_| usable_rect(rect))
            .map(|entry| entry.rect = rect)
            .is_some()
    }

    /// Takes a pane out and tells where it was docked. `None` if it is not
    /// open, `Some(None)` if it floated.
    pub(super) fn remove(&mut self, pane: &K) -> Option<Option<Place<K>>> {
        if let Some(index) = self.floating.iter().position(|entry| &entry.pane == pane) {
            self.floating.remove(index);
            return Some(None);
        }
        let place = self.place(pane)?;
        let root = self.root.as_mut().expect("a docked pane has a root");
        root.retain(&mut |open| open != pane);
        self.normalize();
        Some(Some(place))
    }

    fn place(&self, pane: &K) -> Option<Place<K>> {
        let path = self.path(pane)?;
        let root = self.root.as_ref()?;
        let node = root.at(&path)?;
        let DockNodeKind::Tabs { panes, .. } = &node.kind else {
            return None;
        };
        let index = panes.iter().position(|open| open == pane)?;
        let Some((&last, parent)) = path.split_last().filter(|_| panes.len() == 1) else {
            return Some(Place::Tab {
                siblings: panes.iter().filter(|open| *open != pane).cloned().collect(),
                index,
            });
        };
        let DockNodeKind::Split { axis, children } = &root.at(parent)?.kind else {
            return None;
        };
        // It goes back before what followed it, or after what came before.
        let (neighbour, leading) = match children.get(last + 1) {
            Some(next) => (next, true),
            None => (&children[last - 1], false),
        };
        Some(Place::Beside {
            neighbours: neighbour.panes().cloned().collect(),
            side: match (axis, leading) {
                (Axis::Horizontal, true) => DockSide::Left,
                (Axis::Horizontal, false) => DockSide::Right,
                (Axis::Vertical, true) => DockSide::Top,
                (Axis::Vertical, false) => DockSide::Bottom,
            },
            share: node.weight,
        })
    }

    /// Docks a pane that is not open where it was before, as far as that
    /// place still exists, or else with the first group.
    pub(super) fn restore(&mut self, pane: K, place: Option<&Place<K>>) {
        match place {
            Some(Place::Tab { siblings, index }) => {
                if let Some(sibling) = siblings.iter().find(|open| self.path(open).is_some()) {
                    let sibling = sibling.clone();
                    self.insert_tab(&sibling, *index, pane);
                    return;
                }
            }
            Some(Place::Beside {
                neighbours,
                side,
                share,
            }) => {
                let common = neighbours
                    .iter()
                    .filter_map(|open| self.path(open))
                    .reduce(|a, b| {
                        let shared = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
                        a[..shared].to_vec()
                    });
                if let Some(path) = common {
                    self.insert_beside(&path, *side, pane, Share::OfSplit(*share));
                    return;
                }
            }
            None => {}
        }
        match self.root.as_ref().and_then(|root| root.panes().next()) {
            Some(first) => {
                let first = first.clone();
                self.insert_tab(&first, usize::MAX, pane);
            }
            None => self.root = Some(DockNode::pane(pane)),
        }
    }

    fn insert_tab(&mut self, target: &K, index: usize, pane: K) {
        let Some(DockNodeKind::Tabs { panes, active }) = self.group_mut(target) else {
            unreachable!("the target is docked");
        };
        let index = index.min(panes.len());
        panes.insert(index, pane);
        *active = index;
    }

    /// Puts a pane in a new group beside the part at `path`.
    fn insert_beside(&mut self, path: &[usize], side: DockSide, pane: K, share: Share) {
        let (Share::OfPart(room) | Share::OfSplit(room)) = share;
        let room = room.clamp(0.05, 0.95);
        let added = DockNode::pane(pane).weight(room);
        let Some(root) = &mut self.root else {
            self.root = Some(added);
            return self.normalize();
        };
        let split = path.split_last().filter(|(_, parent)| {
            matches!(share, Share::OfSplit(_))
                && matches!(
                    root.at(parent).map(DockNode::kind),
                    Some(DockNodeKind::Split { axis, .. }) if *axis == side.axis()
                )
        });
        let (path, sibling) = match split {
            Some((&index, parent)) => (parent, Some(index)),
            None => (path, None),
        };
        let node = root.at_mut(path).expect("the path was just looked up");
        match (&mut node.kind, sibling) {
            (DockNodeKind::Split { children, .. }, Some(index)) => {
                for child in &mut *children {
                    child.weight *= 1. - room;
                }
                children.insert(index + usize::from(!side.is_leading()), added);
            }
            _ => {
                let weight = node.weight;
                let old = std::mem::replace(node, DockNode::tabs([])).weight(1. - room);
                let children = if side.is_leading() {
                    [added, old]
                } else {
                    [old, added]
                };
                *node = DockNode::split(side.axis(), children);
                node.weight = weight;
            }
        }
        self.normalize();
    }

    /// Gives the parts of the split at `path` new shares.
    pub(super) fn set_shares(&mut self, path: &[usize], shares: &[f32]) -> bool {
        let node = self.root.as_mut().and_then(|root| root.at_mut(path));
        let Some(DockNodeKind::Split { children, .. }) = node.map(|node| &mut node.kind) else {
            return false;
        };
        if children.len() != shares.len() {
            return false;
        }
        for (child, share) in children.iter_mut().zip(shares) {
            child.weight = usable_weight(*share);
        }
        self.normalize();
        true
    }

    pub(super) fn path(&self, pane: &K) -> Option<Vec<usize>> {
        fn find<K: PartialEq>(node: &DockNode<K>, pane: &K, path: &mut Vec<usize>) -> bool {
            match &node.kind {
                DockNodeKind::Tabs { panes, .. } => panes.contains(pane),
                DockNodeKind::Split { children, .. } => {
                    children.iter().enumerate().any(|(index, child)| {
                        path.push(index);
                        let found = find(child, pane, path);
                        if !found {
                            path.pop();
                        }
                        found
                    })
                }
            }
        }
        let mut path = Vec::new();
        find(self.root.as_ref()?, pane, &mut path).then_some(path)
    }

    fn group_mut(&mut self, pane: &K) -> Option<&mut DockNodeKind<K>> {
        let path = self.path(pane)?;
        Some(&mut self.root.as_mut()?.at_mut(&path)?.kind)
    }
}

fn usable_rect(rect: Rect) -> bool {
    [rect.origin.x, rect.origin.y]
        .iter()
        .all(|value| value.is_finite())
        && [rect.size.width, rect.size.height]
            .iter()
            .all(|value| value.is_finite() && *value > 0.)
}

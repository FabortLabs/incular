//! The ordered composition behind a [`ScrollPhysics`](crate::ScrollPhysics)
//! value.
//!
//! Physics resolve to one flat value, but Flutter also remembers which
//! policies were composed and in what order: `toString` prints the chain,
//! and a scroll view recreates its position only when the chain's kinds
//! change (`ScrollPhysics.shouldUpdate`). Each value keeps its own kind
//! inline and the rest of its chain as an interned id, so the value stays
//! small and `Copy`, and composing the same chains again neither allocates
//! nor grows the table.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::ScrollDecelerationRate;

/// One policy in a [`ScrollPhysics`](crate::ScrollPhysics) composition, the
/// counterpart of a Flutter `ScrollPhysics` subclass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollPhysicsKind {
    /// Flutter `ClampingScrollPhysics`.
    Clamping,
    /// Flutter `BouncingScrollPhysics` with its deceleration rate.
    Bouncing(ScrollDecelerationRate),
    /// Flutter `PageScrollPhysics`.
    Page,
    /// Flutter `FixedExtentScrollPhysics`: snapping to fixed-extent items.
    FixedExtent,
    /// Flutter `AlwaysScrollableScrollPhysics`.
    AlwaysScrollable,
    /// Flutter `NeverScrollableScrollPhysics`.
    NeverScrollable,
    /// An application policy made with
    /// [`ScrollPhysics::custom`](crate::ScrollPhysics::custom), named by its
    /// label.
    Custom(&'static str),
}

impl ScrollPhysicsKind {
    /// The Flutter class name, or the label of a custom policy.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Clamping => "ClampingScrollPhysics",
            Self::Bouncing(_) => "BouncingScrollPhysics",
            Self::Page => "PageScrollPhysics",
            Self::FixedExtent => "FixedExtentScrollPhysics",
            Self::AlwaysScrollable => "AlwaysScrollableScrollPhysics",
            Self::NeverScrollable => "NeverScrollableScrollPhysics",
            Self::Custom(label) => label,
        }
    }
}

/// The compact form of a [`ScrollPhysicsKind`] stored in every physics
/// value: four bytes, with custom labels interned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Link {
    Clamping,
    Bouncing(ScrollDecelerationRate),
    Page,
    FixedExtent,
    AlwaysScrollable,
    NeverScrollable,
    Custom(u16),
}

impl Link {
    /// The link of a custom policy named `label`.
    pub(crate) fn custom(label: &'static str) -> Self {
        let mut table = table();
        let next = table.labels.len();
        let index = *table.label_index.entry(label).or_insert_with(|| {
            u16::try_from(next).expect("fewer than 2^16 custom scroll physics labels")
        });
        if usize::from(index) == next {
            table.labels.push(label);
        }
        Self::Custom(index)
    }

    pub(crate) fn kind(self) -> ScrollPhysicsKind {
        match self {
            Self::Clamping => ScrollPhysicsKind::Clamping,
            Self::Bouncing(rate) => ScrollPhysicsKind::Bouncing(rate),
            Self::Page => ScrollPhysicsKind::Page,
            Self::FixedExtent => ScrollPhysicsKind::FixedExtent,
            Self::AlwaysScrollable => ScrollPhysicsKind::AlwaysScrollable,
            Self::NeverScrollable => ScrollPhysicsKind::NeverScrollable,
            Self::Custom(index) => ScrollPhysicsKind::Custom(table().labels[usize::from(index)]),
        }
    }
}

/// The interned ancestors of a physics value: every policy after its own.
/// Zero is the empty chain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Ancestors(u32);

impl Ancestors {
    pub(crate) const NONE: Self = Self(0);

    /// `head`'s chain followed by `ancestors`: the ancestors a value gets
    /// when it is composed over a parent whose own link is `head`.
    pub(crate) fn concat(self, head: Link, ancestors: Ancestors) -> Self {
        let mut table = table();
        if let Some(&chain) = table.concatenated.get(&(self, head, ancestors)) {
            return chain;
        }
        let mut links = table.chains[self.0 as usize].to_vec();
        links.push(head);
        links.extend_from_slice(&table.chains[ancestors.0 as usize]);
        let chain = table.intern(links);
        table.concatenated.insert((self, head, ancestors), chain);
        chain
    }

    /// The links of this chain, nearest first.
    pub(crate) fn links(self) -> Box<[Link]> {
        table().chains[self.0 as usize].clone()
    }
}

struct ChainTable {
    chains: Vec<Box<[Link]>>,
    index: HashMap<Box<[Link]>, Ancestors>,
    concatenated: HashMap<(Ancestors, Link, Ancestors), Ancestors>,
    labels: Vec<&'static str>,
    label_index: HashMap<&'static str, u16>,
}

impl ChainTable {
    fn intern(&mut self, links: Vec<Link>) -> Ancestors {
        let links = links.into_boxed_slice();
        if let Some(&chain) = self.index.get(&links) {
            return chain;
        }
        let chain = Ancestors(
            u32::try_from(self.chains.len()).expect("fewer than 2^32 distinct physics chains"),
        );
        self.chains.push(links.clone());
        self.index.insert(links, chain);
        chain
    }
}

fn table() -> std::sync::MutexGuard<'static, ChainTable> {
    static CHAINS: LazyLock<Mutex<ChainTable>> = LazyLock::new(|| {
        let empty: Box<[Link]> = Box::new([]);
        Mutex::new(ChainTable {
            index: HashMap::from([(empty.clone(), Ancestors::NONE)]),
            chains: vec![empty],
            concatenated: HashMap::new(),
            labels: Vec::new(),
            label_index: HashMap::new(),
        })
    });
    CHAINS.lock().unwrap_or_else(PoisonError::into_inner)
}

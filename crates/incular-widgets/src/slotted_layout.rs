//! Retained child layout by typed slots rather than positional wrappers.

use std::{
    collections::{HashMap, HashSet},
    fmt::Debug,
    hash::Hash,
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Offset, Size, ValueKey};

use crate::Widget;
use crate::custom_layout::CustomLayoutDelegate;
use crate::tree::WidgetKind;

/// A layout can only measure a mounted child once in the same pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the slotted layout measured one child twice")]
pub struct RepeatedSlotLayout;

/// Two children were assigned the same slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the slotted layout assigns two children to one slot")]
pub struct DuplicateRenderSlot;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SlotIdentity<S>(S);

/// The measured children of a slotted render-object widget.
pub struct SlottedLayoutContext<'a, S> {
    slots: &'a HashMap<S, usize>,
    measure: &'a mut dyn FnMut(usize, Constraints) -> Size,
    offsets: &'a mut [Offset],
    measured: &'a mut [bool],
}

impl<S: Eq + Hash> SlottedLayoutContext<'_, S> {
    /// Whether this slot has a mounted child.
    #[must_use]
    pub fn has_child(&self, slot: &S) -> bool {
        self.slots.contains_key(slot)
    }

    /// Lays out a mounted child, or returns None for an empty slot.
    ///
    /// # Errors
    /// Returns an error if the same child was already measured this pass.
    pub fn layout_child(
        &mut self,
        slot: &S,
        constraints: Constraints,
    ) -> Result<Option<Size>, RepeatedSlotLayout> {
        let Some(&index) = self.slots.get(slot) else {
            return Ok(None);
        };
        if std::mem::replace(&mut self.measured[index], true) {
            return Err(RepeatedSlotLayout);
        }
        Ok(Some((self.measure)(index, constraints)))
    }

    /// Places the mounted child; returns false for an empty slot.
    pub fn position_child(&mut self, slot: &S, offset: Offset) -> bool {
        let Some(&index) = self.slots.get(slot) else {
            return false;
        };
        self.offsets[index] = offset;
        true
    }
}

type DebugName<S> = Rc<dyn Fn(&S) -> String>;

type PerformLayout = dyn Fn(
    Constraints,
    &mut dyn FnMut(usize, Constraints) -> Size,
    &mut [Offset],
    &mut [bool],
) -> Size;

/// Native retained counterpart of Flutter's slotted render-object widget.
/// Slots are typed (including Option slots) and do not wrap children.
/// A normal widget key follows its child between slots; an unkeyed child
/// is reconciled by its slot. The box can size itself from its children.
pub struct SlottedRenderObjectWidget<S> {
    slots: Rc<HashMap<S, usize>>,
    layout: Rc<PerformLayout>,
    children: Vec<Widget>,
    paint_order: Option<Rc<[usize]>>,
    debug_name: Option<DebugName<S>>,
}

impl<S: Clone + Debug + Eq + Hash + 'static> SlottedRenderObjectWidget<S> {
    /// Associates the present children with unique slots. Unknown slots are
    /// empty. The callback must lay out each mounted child once and returns
    /// the parent size, which is constrained by the incoming constraints.
    ///
    /// # Errors
    /// Returns an error if two children were assigned the same slot.
    pub fn try_new(
        slots: impl IntoIterator<Item = (S, Widget)>,
        layout: impl Fn(Constraints, &mut SlottedLayoutContext<'_, S>) -> Size + 'static,
    ) -> Result<Self, DuplicateRenderSlot> {
        let mut indices = HashMap::new();
        let mut children = Vec::new();
        for (slot, child) in slots {
            if indices.insert(slot.clone(), children.len()).is_some() {
                return Err(DuplicateRenderSlot);
            }
            children.push(if child.key().is_none() {
                child.with_key(ValueKey::new(SlotIdentity(slot)))
            } else {
                child
            });
        }
        let indices = Rc::new(indices);
        let perform = {
            let indices = indices.clone();
            move |constraints,
                  measure: &mut dyn FnMut(usize, Constraints) -> Size,
                  offsets: &mut [Offset],
                  measured: &mut [bool]| {
                layout(
                    constraints,
                    &mut SlottedLayoutContext {
                        slots: &indices,
                        measure,
                        offsets,
                        measured,
                    },
                )
            }
        };
        Ok(Self {
            slots: indices,
            layout: Rc::new(perform),
            children,
            paint_order: None,
            debug_name: None,
        })
    }

    /// Supplies labels for diagnostic child edges. The callback is called
    /// only by inspection; it is not part of layout, paint or key identity.
    #[must_use]
    pub fn with_slot_debug_names(mut self, describe: impl Fn(&S) -> String + 'static) -> Self {
        self.debug_name = Some(Rc::new(describe));
        self
    }

    /// The explicitly supplied slot label or the type's Debug representation.
    #[must_use]
    pub fn debug_name_for_slot(&self, slot: &S) -> String {
        describe_slot(self.debug_name.as_deref(), slot)
    }

    /// Overrides the order of child painting, back to front. Empty slots
    /// and repeated mentions are ignored. Unlisted children remain mounted
    /// and laid out but are not painted or hit through this render object.
    #[must_use]
    pub fn paint_order(mut self, slots: impl IntoIterator<Item = S>) -> Self {
        let mut seen = HashSet::new();
        self.paint_order = Some(
            slots
                .into_iter()
                .filter_map(|slot| self.slots.get(&slot).copied())
                .filter(|index| seen.insert(*index))
                .collect(),
        );
        self
    }
}

fn describe_slot<S: Debug>(name: Option<&dyn Fn(&S) -> String>, slot: &S) -> String {
    name.map_or_else(|| format!("{slot:?}"), |describe| describe(slot))
}

impl<S: Debug + 'static> From<SlottedRenderObjectWidget<S>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SlottedRenderObjectWidget<S>) -> Self {
        let slots = value.slots;
        let names = value.debug_name;
        let debug_children = Rc::new(move || {
            let mut labels = vec![String::new(); slots.len()];
            for (slot, &index) in slots.iter() {
                labels[index] = describe_slot(names.as_deref(), slot);
            }
            labels
        });
        Widget::from_kind(WidgetKind::CustomLayout {
            delegate: CustomLayoutDelegate::Slotted(SlottedLayout {
                layout: value.layout,
                paint_order: value.paint_order,
                debug_children,
            }),
            children: value.children,
        })
    }
}

/// Erased render configuration for a typed slotted widget.
#[derive(Clone)]
#[doc(hidden)]
pub struct SlottedLayout {
    layout: Rc<PerformLayout>,
    paint_order: Option<Rc<[usize]>>,
    debug_children: Rc<dyn Fn() -> Vec<String>>,
}

impl SlottedLayout {
    pub(crate) fn perform(
        &self,
        constraints: Constraints,
        child_count: usize,
        measure: &mut dyn FnMut(usize, Constraints) -> Size,
    ) -> Result<(Size, Vec<Offset>), usize> {
        let mut offsets = vec![Offset::ZERO; child_count];
        let mut measured = vec![false; child_count];
        let size = (self.layout)(constraints, measure, &mut offsets, &mut measured);
        match measured.iter().position(|measured| !measured) {
            Some(missing) => Err(missing),
            None => Ok((constraints.constrain(size), offsets)),
        }
    }

    pub(crate) fn debug_child_names(&self) -> Vec<String> {
        (self.debug_children)()
    }

    pub(crate) fn paint_order(&self) -> Option<&[usize]> {
        self.paint_order.as_deref()
    }
}

impl PartialEq for SlottedLayout {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.layout, &other.layout) && self.paint_order == other.paint_order
    }
}

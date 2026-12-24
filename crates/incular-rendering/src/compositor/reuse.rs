//! Reusing what unchanged subtrees added to the last flatten.
//!
//! A structural flatten records, for every layer it walks, where that
//! layer's commands and picture placements landed in the output: its *span*.
//! The next flatten copies the span of a layer whose subtree has not changed
//! and is drawn with the same world transform and clip, instead of walking
//! the subtree again. A change to one row of a long list then walks the path
//! from the root to that row and copies every other row.
//!
//! A change marks the changed layer and every ancestor
//! ([`LayerTree::changed`]), so a clean layer is one whose mark predates the
//! flatten in progress. Spans are stored relative to the span of the layer
//! the walk entered them from, and each walk of a layer gives its content a
//! new *block* identity. A copied span keeps its block, so the spans recorded
//! inside it stay valid: a later flatten that walks the copied layer again
//! still finds its clean children in the previous output.
//!
//! The same marks keep the subtree generations and bounds that effect layers
//! compute from their whole subtree valid across flattens
//! ([`FlattenReuse::keeps`]), so an effect on the path to a change does not
//! walk its unchanged descendants to describe itself either.
//!
//! Spans are recorded only by [`LayerTree::flatten`]. A follower's output
//! depends on its leader, outside the subtree being walked, so each flatten
//! marks every follower changed first. Inside a slot, a span is keyed by the
//! slot walk state it starts in as well ([`SlotContext`]), and a span whose
//! walk began a slot is never copied, since its commands name the slot by
//! table index. Spans of a slotted scene point into the placements as
//! recorded, before slot offsets moved them, so moving slots keeps them.
//! Anything that rewrites the published output or those placements outside a
//! walk forgets every span ([`LayerTree::forget_flatten_spans`]).

use super::*;

/// Where the last flatten put one layer's output, relative to the span of
/// the layer the walk entered it from.
#[derive(Clone, Copy, Debug)]
struct Span {
    world: Transform,
    /// Identity of this layer's recorded content; kept when it is copied.
    block: u32,
    /// The block of the enclosing span this one was placed in.
    parent_block: u32,
    /// Generation of the layer: with the index the span is stored under,
    /// its [`LayerId`].
    generation: u32,
    /// Arena index of the layer that enclosing span belongs to, whose
    /// block says whether it still is that layer. Zero at the top of the
    /// scene, where `parent_block` is the published block.
    parent_layer: u32,
    clip: Option<Rect>,
    /// The number of the slot walk state the span started in, shifted
    /// left by two, with [`BEGAN_SLOT`] and [`ISOLATES`]. Zero for a span
    /// outside every slot, the common case, which one comparison checks.
    slots: u32,
    /// Start (relative to the enclosing span) and length of the commands.
    commands: (u32, u32),
    /// Start (relative to the enclosing span) and length of the placements.
    pictures: (u32, u32),
    /// Diagnostics the walk of this span counted.
    culled: u32,
    elided: u32,
}

/// The part of a [`Span`] that copying it reads.
#[derive(Clone, Copy, Debug)]
struct SpanOutput {
    /// Lengths of the commands and of the placements.
    commands: u32,
    pictures: u32,
    slots: u32,
    culled: u32,
    elided: u32,
}

impl Span {
    #[inline(always)]
    fn output(&self) -> SpanOutput {
        SpanOutput {
            commands: self.commands.1,
            pictures: self.pictures.1,
            slots: self.slots,
            culled: self.culled,
            elided: self.elided,
        }
    }
}

/// [`Span::slots`]: the walk of the span began a slot, so it is never
/// copied; its commands name the slot by table index.
const BEGAN_SLOT: u32 = 1;
/// [`Span::slots`]: the span holds a layer that isolates into a texture.
const ISOLATES: u32 = 2;

/// A span's absolute position in the last flatten's output.
#[derive(Clone, Copy, Debug)]
struct Located {
    block: u32,
    commands: u32,
    pictures: u32,
}

/// The span the walk is inside.
#[derive(Clone, Copy, Debug)]
pub(super) struct Outer {
    block: u32,
    /// Arena index of the layer whose walk this block holds; zero at the
    /// top of the scene.
    layer: u32,
    commands: u32,
    pictures: u32,
    /// Where the same layer's span sat in the last output, when its
    /// children can be found there.
    previous: Option<Located>,
}

/// How [`LayerTree::begin_span`] started a layer.
pub(super) enum SpanStart {
    /// The layer's span was copied from the last flatten.
    Copied,
    /// The layer is walked, recording its span when there is a walk.
    Walk(Option<SpanWalk>),
}

/// A walk of one layer that will record its span.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpanWalk {
    outer: Outer,
    culled: u64,
    elided: u64,
    context: u32,
    marks: (u32, u32),
}

#[derive(Debug)]
pub(super) struct FlattenReuse {
    /// Number of the next structural flatten. Changes made before it carry
    /// this number in [`Layer::changed_at`].
    pub(super) flattens: u64,
    /// While not empty, stable-bounds edits to these pictures are the only
    /// pending changes. A picture may appear more than once.
    repaints: Vec<LayerId>,
    /// Where the published scene holds each of `repaints`; empty between
    /// flattens.
    repaint_ranges: Vec<(std::ops::Range<usize>, LayerId)>,
    /// Walk counts to replay when updating the published buffer in place.
    culled: u64,
    elided: u64,
    /// Whether the flatten in progress records and copies spans.
    active: bool,
    /// The output block of the last flatten, while its spans can be found
    /// in the published list; zero when they cannot.
    published: u32,
    /// Results kept by flattens before this one are forgotten.
    floor: u64,
    /// Commands at the start of the flatten in progress known to equal the
    /// published ones, or `None` once the two are known to differ.
    matched: Option<u32>,
    /// Depth of [`LayerTree::begin_unrecorded`] parts the walk is inside.
    unrecorded: u32,
    /// Whether the last output may hold layers that no span places.
    unplaced: bool,
    /// Blocks are 32 bits so that spans stay small; long before they run
    /// out, [`Self::renew_blocks`] starts over.
    next_block: u32,
    /// Dense scenes keep direct indexing. A viewport may visit only
    /// the first few pictures of a long list and a root allocated after
    /// all of them. Across large gaps allocate only the pages we visit.
    spans: Vec<Option<Span>>,
    sparse: Vec<Option<Box<[Option<Span>; MEMO_PAGE_SLOTS]>>>,
    /// The picture placements of the last flatten.
    previous_pictures: Vec<FlattenedPicture>,
    /// Whether the last flatten kept its placements, as spans recorded
    /// them, with the slots that move them.
    pub(super) slotted: bool,
    outer: Outer,
}

impl Default for FlattenReuse {
    fn default() -> Self {
        Self {
            flattens: 1,
            repaints: Vec::new(),
            repaint_ranges: Vec::new(),
            culled: 0,
            elided: 0,
            active: false,
            published: 0,
            matched: Some(0),
            next_block: 1,
            unrecorded: 0,
            unplaced: false,
            floor: 0,
            spans: Vec::new(),
            sparse: Vec::new(),
            previous_pictures: Vec::new(),
            slotted: false,
            outer: Outer {
                block: 0,
                layer: 0,
                commands: 0,
                pictures: 0,
                previous: None,
            },
        }
    }
}

impl FlattenReuse {
    #[inline(always)]
    fn span(&self, id: LayerId) -> Option<&Span> {
        self.span_at(id.0.index())
            .filter(|span| span.generation == id.0.generation())
    }

    /// The span stored for whichever layer has arena index `index`.
    #[inline(always)]
    fn span_at(&self, index: u32) -> Option<&Span> {
        let index = index as usize;
        if let Some(slot) = self.spans.get(index) {
            return slot.as_ref();
        }
        let page = self.sparse.get(index / MEMO_PAGE_SLOTS)?.as_deref()?;
        page[index % MEMO_PAGE_SLOTS].as_ref()
    }

    #[inline(always)]
    fn span_mut(&mut self, id: LayerId) -> Option<&mut Span> {
        let index = id.0.index() as usize;
        if let Some(slot) = self.spans.get_mut(index) {
            return slot.as_mut();
        }
        let page = self
            .sparse
            .get_mut(index / MEMO_PAGE_SLOTS)?
            .as_deref_mut()?;
        page[index % MEMO_PAGE_SLOTS].as_mut()
    }

    pub(super) fn remove(&mut self, id: LayerId) {
        let index = id.0.index() as usize;
        if let Some(slot) = self.spans.get_mut(index) {
            *slot = None;
        } else if let Some(entry) = self.sparse.get_mut(index / MEMO_PAGE_SLOTS)
            && let Some(page) = entry
        {
            page[index % MEMO_PAGE_SLOTS] = None;
            if page.iter().all(Option::is_none) {
                *entry = None;
            }
        }
    }

    /// The entry of layer `index`, past the dense prefix of a tree with
    /// `layers` layer slots.
    fn extend_spans(&mut self, index: usize, layers: usize) -> &mut Option<Span> {
        let page = index / MEMO_PAGE_SLOTS;
        // Crossing a gap smaller than a page cannot skip a whole page.
        // Check just the destination to keep the prefix disjoint from
        // every live page. A released page can then become dense again.
        if index - self.spans.len() < MEMO_PAGE_SLOTS
            && self.sparse.get(page).is_none_or(Option::is_none)
        {
            // Doubling can leave half of a large scene's entries unused.
            // No layer lies past the tree's last slot, so stop a little
            // beyond it, with room for a scene that keeps growing.
            let capacity = self.spans.capacity();
            let extent = layers + layers / 8 + MEMO_PAGE_SLOTS;
            if index >= capacity && index < extent && extent < capacity * 2 {
                self.spans.reserve_exact(extent - self.spans.len());
            }
            self.spans.resize(index + 1, None);
            return &mut self.spans[index];
        }
        if self.sparse.len() <= page {
            self.sparse.resize_with(page + 1, || None);
        }
        let entries = self.sparse[page].get_or_insert_with(|| Box::new([None; MEMO_PAGE_SLOTS]));
        &mut entries[index % MEMO_PAGE_SLOTS]
    }

    /// The flatten in progress, when results computed now (subtree
    /// generations and bounds) stay valid until the layer changes; zero
    /// otherwise.
    pub(super) fn kept_flatten(&self) -> u64 {
        if self.active { self.flattens } else { 0 }
    }

    /// Whether a result kept by `flatten` still holds for a layer whose last
    /// change below it is `changed_at`.
    pub(super) fn keeps(&self, flatten: u64, changed_at: u64) -> bool {
        self.active && flatten != 0 && flatten >= self.floor && changed_at <= flatten
    }

    fn next_block(&mut self) -> u32 {
        let block = self.next_block;
        self.next_block = block
            .checked_add(1)
            .expect("a flatten walks fewer than 2^31 layers");
        block
    }

    /// Starts block identities over once half of them are used, before a
    /// flatten needs any. No span may outlive that: its block could be
    /// handed out again. The flatten then walks the whole scene.
    fn renew_blocks(&mut self) {
        if self.next_block > u32::MAX / 2 {
            self.next_block = 1;
            self.published = 0;
            self.spans.clear();
            self.sparse.clear();
        }
    }
}

/// Whether the commands `kind` records around its children depend on what
/// those children paint, not only on where they are: the generation that
/// keys the texture of an isolated effect does.
fn describes_content(kind: &LayerKind) -> bool {
    match kind {
        LayerKind::Transform { sampling, .. } => sampling.is_some(),
        LayerKind::ClipRect { coverage, .. }
        | LayerKind::ClipRRect { coverage, .. }
        | LayerKind::ClipOval { coverage, .. }
        | LayerKind::ClipRSuperellipse { coverage, .. }
        | LayerKind::ClipPath { coverage, .. } => *coverage == ClipCoverage::AntiAliasWithSaveLayer,
        // Links are published for a patched scene too, and place a follower
        // whatever it shows.
        LayerKind::ImageOpacity { .. }
        | LayerKind::AnnotatedRegion { .. }
        | LayerKind::Leader { .. }
        | LayerKind::Follower(_) => false,
        _ => true,
    }
}

impl LayerTree {
    /// Records that `id` changed: the next flatten walks it and every
    /// ancestor again instead of copying them.
    pub(super) fn changed(&mut self, id: LayerId) {
        self.invalidate_scene();
        self.note_change(id);
    }

    /// Only for edits that cannot affect annotation placement, clipping,
    /// order or values. Structural changes must use `changed`.
    pub(super) fn visual_changed(&mut self, id: LayerId) {
        self.scene_dirty = true;
        self.note_change(id);
    }

    /// [`Self::changed`] for a change that does not by itself dirty the
    /// scene (a slot carries it, or the caller already did).
    pub(super) fn note_change(&mut self, id: LayerId) {
        self.reuse.repaints.clear();
        self.mark_changed(id);
    }

    /// Marks `id` and what encloses it for the next structural flatten.
    fn mark_changed(&mut self, id: LayerId) {
        let flatten = self.reuse.flattens;
        let mut current = Some(id);
        // Every ancestor of a layer marked for this flatten is marked too,
        // so the walk ends at the first one already marked.
        while let Some(layer) = current.and_then(|id| self.layers.get_mut(id.0)) {
            if layer.changed_at == flatten {
                break;
            }
            layer.changed_at = flatten;
            current = layer.parent;
        }
    }

    /// Where the published scene holds the commands of `id`, a layer just
    /// taken out of the arena, found by adding up the offsets of its span
    /// and of the spans enclosing it. Each span names the layer it was
    /// placed in, so this costs the layer's depth even after the layer was
    /// taken out of its parent's children. None when the spans cannot place
    /// it.
    pub(super) fn published_commands(&self, id: LayerId) -> Option<std::ops::Range<usize>> {
        if self.reuse.published == 0 {
            return None;
        }
        let span = self.reuse.span(id)?;
        let mut start = span.commands.0 as usize;
        let mut inner = span;
        while inner.parent_block != self.reuse.published {
            let outer = self.reuse.span_at(inner.parent_layer)?;
            if outer.block != inner.parent_block {
                return None;
            }
            start += outer.commands.0 as usize;
            inner = outer;
        }
        Some(start..start + span.commands.1 as usize)
    }

    /// Makes the published scene let go of what `id`, a layer just taken out
    /// of the arena, and its `children` recorded in it. Returns false when
    /// the spans cannot tell where that is.
    ///
    /// A layer without a published span recorded nothing itself. It was
    /// passed over as an identity placement, whose child can still have
    /// one, or lies in a culled subtree.
    pub(super) fn blank_published(&mut self, id: LayerId, children: &[LayerId]) -> bool {
        if self.reuse.published == 0 || self.reuse.unplaced {
            return false;
        }
        if let Some(range) = self.published_commands(id) {
            return self.flatten_published.blank_range(range);
        }
        // The scene may name a culled picture to prepare ahead.
        self.flatten_published.set_prefetch_pictures(None);
        let mut pending = smallvec::SmallVec::<[LayerId; 8]>::from_slice(children);
        while let Some(id) = pending.pop() {
            let Some(layer) = self.layers.get(id.0) else {
                continue;
            };
            if let Some(range) = self.published_commands(id) {
                if !self.flatten_published.blank_range(range) {
                    return false;
                }
                // The layer lives on. Placed in the same parent again it
                // would be found, and copied from the blanked commands.
                self.reuse.remove(id);
            } else {
                pending.extend_from_slice(&layer.children);
            }
        }
        true
    }

    /// Something other than a stable repaint changed.
    pub(super) fn forget_repaints(&mut self) {
        self.reuse.repaints.clear();
    }

    /// Records a repaint of picture `id` that kept its bounds (or, when
    /// `moved`, did not), for `patch_published_pictures`.
    pub(super) fn note_repaint(&mut self, id: LayerId, moved: bool) {
        // Past this many edits a scene is mostly changing, and a list that
        // never flattens must not grow.
        const LIMIT: usize = 256;
        let repaints = &mut self.reuse.repaints;
        let only = !moved && (!self.scene_dirty || !repaints.is_empty());
        if !only || repaints.len() == LIMIT {
            repaints.clear();
        } else if repaints.last() != Some(&id) {
            repaints.push(id);
        }
        self.scene_dirty = true;
        self.mark_changed(id);
    }

    /// Visible, same-bounds repaints leave placements, culling and every
    /// span offset intact, so when nothing else changed the published scene
    /// only needs their new pictures. Replaces all of them or none: a
    /// culled picture has no commands to replace, so repainting one walks
    /// the scene and hands out a new prefetch set.
    pub(super) fn patch_published_pictures(&mut self) -> bool {
        if self.reuse.repaints.is_empty() {
            return false;
        }
        let mut repaints = std::mem::take(&mut self.reuse.repaints);
        let mut ranges = std::mem::take(&mut self.reuse.repaint_ranges);
        if repaints.len() > 1 {
            repaints.sort_unstable_by_key(|id| id.raw());
            repaints.dedup();
        }
        // A slot at rest is demoted by the structural flattens it sits
        // through, so only skip one while a slot moves.
        let patched = (self.slots.is_empty() || self.slots.is_dirty())
            && self.flatten_published.is_unshared()
            && self.flatten_published.retired_opacity_sources().is_empty()
            && repaints.iter().all(|&id| {
                self.patchable_commands(id)
                    .map(|range| ranges.push((range, id)))
                    .is_some()
            })
            && self.flatten_published.patch_pictures(&ranges, |id| {
                match &self.layers.get(id.0)?.kind {
                    LayerKind::Picture { display_list, .. } => Some(display_list),
                    _ => None,
                }
            });
        repaints.clear();
        ranges.clear();
        self.reuse.repaints = repaints;
        self.reuse.repaint_ranges = ranges;
        if patched {
            // The same spans are now current. Advance the epoch so later
            // edits still mark every ancestor, including those shared with
            // these paths. A slot that moved must stay marked until its
            // content is walked at the new placement, so slots keep the
            // epoch; the repainted paths are then walked again with it.
            if self.slots.is_empty() {
                self.reuse.flattens += 1;
            }
            self.diagnostics.layers_culled += self.reuse.culled;
            self.diagnostics.identity_placements_elided += self.reuse.elided;
        }
        patched
    }

    /// Where the published scene holds picture `id`, when nothing else in it
    /// depends on the picture's content.
    fn patchable_commands(&self, id: LayerId) -> Option<std::ops::Range<usize>> {
        let range = self.published_commands(id)?;
        let mut current = id;
        while Some(current) != self.root {
            let child = self.layers.get(current.0)?;
            let parent = child.parent?;
            if child.repeated_in_parent
                || self
                    .layer(parent)
                    .is_none_or(|(kind, _)| describes_content(kind))
            {
                return None;
            }
            current = parent;
        }
        Some(range)
    }

    /// Forgets where the last flatten put every layer, and every subtree
    /// generation and bound kept across flattens, after something changed
    /// that neither can see or the published output was rewritten.
    pub(super) fn forget_flatten_spans(&mut self) {
        self.reuse.repaints.clear();
        self.reuse.published = 0;
        self.reuse.floor = self.reuse.flattens;
    }

    /// Starts a structural flatten, which records spans and copies those of
    /// the last flatten that can still be found.
    pub(super) fn begin_flatten_spans(&mut self) {
        self.placed_pictures.take();
        if std::mem::take(&mut self.reuse.slotted) {
            std::mem::swap(
                self.slots.recorded_pictures_mut(),
                &mut self.reuse.previous_pictures,
            );
        } else {
            std::mem::swap(
                &mut self.flattened_pictures,
                &mut self.reuse.previous_pictures,
            );
        }
        self.flattened_pictures.clear();
        self.reuse.renew_blocks();
        let published = std::mem::take(&mut self.reuse.published);
        // Copied content keeps what an earlier walk left unplaced in it.
        self.reuse.unplaced &= published != 0;
        self.reuse.culled = self.diagnostics.layers_culled;
        self.reuse.elided = self.diagnostics.identity_placements_elided;
        self.reuse.active = true;
        self.reuse.matched = Some(0);
        let block = self.reuse.next_block();
        self.reuse.outer = Outer {
            block,
            layer: 0,
            commands: 0,
            pictures: 0,
            previous: (published != 0).then_some(Located {
                block: published,
                commands: 0,
                pictures: 0,
            }),
        };
    }

    /// Ends a structural flatten whose output is now published.
    pub(super) fn finish_flatten_spans(&mut self) {
        self.reuse.published = self.reuse.outer.block;
        self.reuse.culled = self.diagnostics.layers_culled - self.reuse.culled;
        self.reuse.elided = self.diagnostics.identity_placements_elided - self.reuse.elided;
        self.reuse.active = false;
        self.reuse.flattens += 1;
    }

    /// Copies `id`'s span from the last flatten when nothing below it
    /// changed and it is drawn the same way. Otherwise starts a walk that
    /// records the span; pass it to [`Self::end_span`] once `id` is
    /// flattened.
    pub(super) fn begin_span(
        &mut self,
        id: LayerId,
        world: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
    ) -> SpanStart {
        // Content an effect records in raster axes (a rotated filter), and
        // placements a projection rewrites once recorded, depend on more
        // than the key: neither is recorded nor copied.
        if !self.reuse.active {
            return SpanStart::Walk(None);
        }
        if self.reuse.unrecorded > 0 || self.raster_to_world.is_some() {
            self.reuse.unplaced = true;
            return SpanStart::Walk(None);
        }
        let outer = self.reuse.outer;
        let located = self.locate(id, outer);
        let previous = located.map(|(_, at)| at);
        let context = self.slots.context();
        if let Some((span, at)) = located
            && ((span.slots == 0 && context == 0)
                || (span.slots & BEGAN_SLOT == 0
                    && self.slots.same_context(span.slots >> 2, context)))
            && self.layers.get(id.0).is_some_and(|layer| {
                layer.changed_at < self.reuse.flattens && span.world == world && span.clip == clip
            })
            && self.copy_span(id, span.output(), at, out)
        {
            return SpanStart::Copied;
        }
        let block = self.reuse.next_block();
        self.reuse.outer = Outer {
            block,
            layer: id.0.index(),
            commands: len_u32(out.len()),
            pictures: len_u32(self.flattened_pictures.len()),
            previous,
        };
        SpanStart::Walk(Some(SpanWalk {
            outer,
            culled: self.diagnostics.layers_culled,
            elided: self.diagnostics.identity_placements_elided,
            context,
            marks: self.slots.marks(),
        }))
    }

    /// Records the span of the walk `begin_span` started for `id`.
    pub(super) fn end_span(
        &mut self,
        id: LayerId,
        walk: SpanWalk,
        world: Transform,
        clip: Option<Rect>,
        out: &DisplayList,
    ) {
        let inner = std::mem::replace(&mut self.reuse.outer, walk.outer);
        let outer = walk.outer;
        let (copyable, isolates) = self.slots.copyable(walk.marks);
        let span = Span {
            world,
            block: inner.block,
            parent_block: outer.block,
            generation: id.0.generation(),
            parent_layer: outer.layer,
            clip,
            slots: walk.context << 2
                | if copyable { 0 } else { BEGAN_SLOT }
                | if isolates { ISOLATES } else { 0 },
            commands: (
                inner.commands - outer.commands,
                len_u32(out.len()) - inner.commands,
            ),
            pictures: (
                inner.pictures - outer.pictures,
                len_u32(self.flattened_pictures.len()) - inner.pictures,
            ),
            culled: count_u32(self.diagnostics.layers_culled - walk.culled),
            elided: count_u32(self.diagnostics.identity_placements_elided - walk.elided),
        };
        self.store_span(id, span);
    }

    /// Starts a part of the walk whose placements are rewritten once they
    /// are recorded (a projection): spans inside it are neither recorded
    /// nor copied. Ends with [`Self::end_unrecorded`].
    pub(super) fn begin_unrecorded(&mut self) {
        self.reuse.unrecorded += 1;
    }

    pub(super) fn end_unrecorded(&mut self) {
        self.reuse.unrecorded -= 1;
    }

    /// `id`'s span in the last output, when it was placed in the span the
    /// walk is inside.
    fn locate(&self, id: LayerId, outer: Outer) -> Option<(&Span, Located)> {
        let previous = outer.previous?;
        let span = self.reuse.span(id)?;
        (span.parent_block == previous.block).then_some((
            span,
            Located {
                block: span.block,
                commands: previous.commands + span.commands.0,
                pictures: previous.pictures + span.pictures.0,
            },
        ))
    }

    /// Copies what the span of `id` holds, and moves the span to where the
    /// copy lands. The rest of the span still describes the copy, so only
    /// its place is written.
    #[inline(always)]
    fn copy_span(
        &mut self,
        id: LayerId,
        span: SpanOutput,
        at: Located,
        out: &mut DisplayList,
    ) -> bool {
        let commands = at.commands as usize..(at.commands + span.commands) as usize;
        let pictures = at.pictures as usize..(at.pictures + span.pictures) as usize;
        let Some(placements) = self.reuse.previous_pictures.get(pictures.clone()) else {
            debug_assert!(false, "a located span lies inside the last output");
            return false;
        };
        let commands_start = len_u32(out.len());
        if !out.extend_from_range(&self.flatten_published, commands) {
            debug_assert!(false, "a located span lies inside the last output");
            return false;
        }
        let outer = self.reuse.outer;
        let pictures_start = len_u32(self.flattened_pictures.len());
        // Most spans hold one placement or none; a call to copy them costs
        // more than the copy.
        match placements {
            [] => {}
            [placement] => self.flattened_pictures.push(*placement),
            placements => self.flattened_pictures.extend_from_slice(placements),
        }
        if at.commands == commands_start {
            self.note_copied_in_place(commands_start, span.commands, out);
        }
        if span.slots != 0 {
            self.slots.copy_pictures(
                pictures,
                pictures_start as usize,
                span.slots & ISOLATES != 0,
            );
        }
        self.diagnostics.layers_culled += u64::from(span.culled);
        self.diagnostics.identity_placements_elided += u64::from(span.elided);
        self.diagnostics.layers_reused += 1;
        let moved = self.reuse.span_mut(id).expect("a located span is stored");
        moved.parent_block = outer.block;
        moved.parent_layer = outer.layer;
        moved.commands.0 = commands_start - outer.commands;
        moved.pictures.0 = pictures_start - outer.pictures;
        true
    }

    /// Notes `commands` commands copied from the published list to the same
    /// place `start` in `out`, so that [`Self::republishes`] need not read
    /// them. What was recorded since the previous such copy is compared
    /// here.
    #[inline(always)]
    fn note_copied_in_place(&mut self, start: u32, commands: u32, out: &DisplayList) {
        let Some(matched) = self.reuse.matched else {
            return;
        };
        let same = matched == start
            || out.same_range(&self.flatten_published, matched as usize..start as usize);
        self.reuse.matched = same.then_some(start + commands);
    }

    /// Whether `out`, just recorded by a structural flatten, equals the
    /// published list.
    pub(super) fn republishes(&self, out: &DisplayList) -> bool {
        self.reuse
            .matched
            .is_some_and(|matched| out.same_scene(&self.flatten_published, matched as usize))
    }

    #[inline(always)]
    fn store_span(&mut self, id: LayerId, span: Span) {
        let index = id.0.index() as usize;
        if let Some(slot) = self.reuse.spans.get_mut(index) {
            *slot = Some(span);
        } else {
            let layers = self.layers.slot_count();
            *self.reuse.extend_spans(index, layers) = Some(span);
        }
    }
}

fn len_u32(len: usize) -> u32 {
    u32::try_from(len).expect("a flattened scene holds fewer than 2^32 commands")
}

fn count_u32(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

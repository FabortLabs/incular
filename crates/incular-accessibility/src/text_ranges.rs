//! Text that a desktop reader walks by character, word and line.
//!
//! AccessKit answers such a reader only about nodes that have text runs below
//! them. So each text gets a container, which has the place of the text, and
//! below it one native node per run. Scrolling or moving a text then changes
//! the container alone, and an edit only the runs of the lines it touched.

use super::*;
use std::{
    any::Any,
    hash::{DefaultHasher, Hash, Hasher},
};

/// The text last published for one semantic node.
pub(super) struct PublishedText {
    container: NodeId,
    layout: Arc<dyn Any>,
    transform: Transform,
    selection: Option<TextSelection>,
    text: Box<str>,
    runs: Vec<PublishedRun>,
}

struct PublishedRun {
    node: NodeId,
    line: Option<u64>,
    /// See [`content`].
    content: u64,
    top: f32,
    previous_on_line: Option<NodeId>,
    next_on_line: Option<NodeId>,
    start: usize,
    /// UTF-8 bytes of each character.
    lengths: Box<[u8]>,
}

impl PublishedRun {
    fn stands_for(&self, line: &SemanticTextLine) -> bool {
        self.line.is_some() && self.line == line.identity
    }

    /// Whether a reader that knows `other` learns nothing from this.
    fn says_what(&self, other: &Self) -> bool {
        self.content == other.content
            && self.top == other.top
            && self.previous_on_line == other.previous_on_line
            && self.next_on_line == other.next_on_line
    }
}

impl PublishedText {
    fn is_laid_out_like(&self, text: &SemanticText<'_>) -> bool {
        // Holding on to the old layout keeps its address from being reused.
        std::ptr::addr_eq(Arc::as_ptr(&self.layout), Arc::as_ptr(&text.layout))
    }

    fn is_placed_like(&self, text: &SemanticText<'_>) -> bool {
        self.is_laid_out_like(text)
            && self.transform == text.transform
            && self.selection == text.selection
    }

    fn position(&self, byte: usize) -> TextPosition {
        let index = self
            .runs
            .partition_point(|run| run.start <= byte)
            .saturating_sub(1);
        let run = &self.runs[index];
        let mut offset = run.start;
        let character_index = run
            .lengths
            .iter()
            .take_while(|&&length| {
                offset += usize::from(length);
                offset <= byte
            })
            .count();
        TextPosition {
            node: run.node,
            character_index,
        }
    }

    fn byte_offset(&self, position: TextPosition) -> Option<usize> {
        let run = self.runs.iter().find(|run| run.node == position.node)?;
        let characters = run.lengths.get(..position.character_index)?;
        Some(
            run.start
                + characters
                    .iter()
                    .map(|&length| usize::from(length))
                    .sum::<usize>(),
        )
    }

    fn native_ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::once(self.container).chain(self.runs.iter().map(|run| run.node))
    }
}

/// What a sync publishes even if it has not changed.
#[derive(Clone, Copy)]
pub(super) struct Force {
    pub(super) all: bool,
    /// The places of all texts, for a new scale.
    pub(super) place: bool,
    pub(super) scale_factor: f64,
}

/// What a sync found out about the texts.
#[derive(Default)]
pub(super) struct TextChanges {
    /// Native nodes of the texts.
    pub(super) nodes: Vec<(NodeId, Node)>,
    /// Nodes that have a text, have lost it, or point into one that changed.
    pub(super) owners: Vec<SemanticNodeId>,
    /// Whether the text at hand got other native nodes.
    regrouped: bool,
}

/// The text of a node whose text a reader can walk. AccessKit offers that for
/// editors and labels, and a password stays in the application.
fn readable_text(node: &SemanticNode) -> Option<&str> {
    if node.state.obscured {
        return None;
    }
    match node.role {
        Role::TextField | Role::TextArea | Role::SearchField => {
            Some(node.value.as_deref().unwrap_or_default())
        }
        Role::Text => node.value.as_deref().or(node.label.as_deref()),
        _ => None,
    }
}

impl AccessKitProjection {
    /// Whether a text has moved, scrolled, been laid out again or got another
    /// selection, none of which the semantics have to show.
    pub(super) fn texts_moved(&self, source: &dyn SemanticTextSource) -> bool {
        let mut moved = false;
        source.visit_semantic_texts(&mut |text| {
            moved = moved
                || self
                    .texts
                    .get(&text.node)
                    .is_some_and(|published| !published.is_placed_like(&text));
        });
        moved
    }

    /// Publishes the texts that changed. `self.previous` holds every node that
    /// is published by now.
    pub(super) fn sync_texts(
        &mut self,
        tree: &SemanticsTree,
        source: &dyn SemanticTextSource,
        force: Force,
    ) -> TextChanges {
        let mut changes = TextChanges::default();
        let mut published = std::mem::take(&mut self.texts);
        source.visit_semantic_texts(&mut |text| {
            let Some(value) = tree.node(text.node).and_then(readable_text) else {
                return;
            };
            // One node may speak for several texts, and then reads as the first.
            if !self.previous.contains_key(&text.node) || self.texts.contains_key(&text.node) {
                return;
            }
            let old = published.remove(&text.node);
            if let Some(new) = self.sync_text(&text, value, old, force, &mut changes) {
                self.texts.insert(text.node, new);
            }
        });
        for (node, text) in published {
            for id in text.native_ids() {
                self.native_to_semantic.remove(&id);
            }
            changes.owners.push(node);
        }
        changes
    }

    /// Hangs the published text of a node below it, and selects in it.
    pub(super) fn attach_text(
        &self,
        semantic: &SemanticNode,
        children: &mut Vec<NodeId>,
        node: &mut Node,
    ) {
        let Some(text) = self.texts.get(&semantic.id) else {
            return;
        };
        children.push(text.container);
        if let Some(selection) = text.selection.or(semantic.state.selection) {
            node.set_text_selection(AccessKitSelection {
                anchor: text.position(selection.base),
                focus: text.position(selection.extent),
            });
        }
    }

    /// The bytes of a node's value that a native selection names.
    pub(super) fn selected_bytes(
        &self,
        node: SemanticNodeId,
        selection: &AccessKitSelection,
    ) -> Option<(usize, usize)> {
        let text = self.texts.get(&node)?;
        Some((
            text.byte_offset(selection.anchor)?,
            text.byte_offset(selection.focus)?,
        ))
    }

    /// Publishes what changed about one text, which now reads `value`.
    fn sync_text(
        &mut self,
        text: &SemanticText<'_>,
        value: &str,
        old: Option<PublishedText>,
        force: Force,
        changes: &mut TextChanges,
    ) -> Option<PublishedText> {
        let laid_out_alike = old
            .as_ref()
            .is_some_and(|old| old.is_laid_out_like(text) && *old.text == *value);
        let reselected = old
            .as_ref()
            .is_none_or(|old| old.selection != text.selection);
        let moved = old
            .as_ref()
            .is_none_or(|old| old.transform != text.transform);
        let (container, mut runs, value) = match old {
            Some(old) if laid_out_alike => (old.container, old.runs, old.text),
            Some(old) => (old.container, old.runs, value.into()),
            None => (self.native_id_for(text.node)?, Vec::new(), value.into()),
        };
        let mut relaid = false;
        changes.regrouped = false;
        if force.all || !laid_out_alike {
            let first = changes.nodes.len();
            runs = self.sync_runs(text, &value, runs, force.all, changes)?;
            relaid = changes.regrouped || changes.nodes.len() > first;
        }
        if force.all || force.place || moved || changes.regrouped {
            let mut node = Node::new(AccessKitRole::GenericContainer);
            node.set_transform(
                accesskit::Affine::scale(force.scale_factor)
                    * accesskit::Affine::new(text.transform.coefficients()),
            );
            node.set_children(runs.iter().map(|run| run.node).collect::<Vec<_>>());
            changes.nodes.push((container, node));
        }
        if relaid || reselected {
            changes.owners.push(text.node);
        }
        Some(PublishedText {
            container,
            layout: text.layout.clone(),
            transform: text.transform,
            selection: text.selection,
            text: value,
            runs,
        })
    }

    /// Publishes the runs that differ from `old`. An edit leaves the lines
    /// before and after it alone, so those are not even looked at.
    fn sync_runs(
        &mut self,
        text: &SemanticText<'_>,
        value: &str,
        mut old: Vec<PublishedRun>,
        all: bool,
        changes: &mut TextChanges,
    ) -> Option<Vec<PublishedRun>> {
        let lines = text.lines.lines(value);
        debug_assert!(!lines.is_empty(), "even empty text has a line");
        let (mut before, mut after) = (0, 0);
        let (mut head, mut tail) = (0, old.len());
        if !all {
            let mut firsts = starts_of_lines(&old);
            while let (Some(line), Some(&first)) = (lines.get(before), firsts.get(before))
                && old[first].stands_for(line)
                && old[first].start == line.start
                && old[first].top == line.top
            {
                before += 1;
            }
            // What begins a word can depend on the rest of the paragraph.
            let continues = |line: usize| {
                lines
                    .get(line)
                    .is_some_and(|line| !value[..line.start].ends_with('\n'))
            };
            while before > 0 && continues(before) {
                before -= 1;
            }
            head = firsts.get(before).copied().unwrap_or(old.len());
            firsts.drain(..before);
            // Lines that went up or down are published again below.
            while after < lines.len() - before
                && let Some(&first) = firsts.iter().rev().nth(after)
                && let line = &lines[lines.len() - 1 - after]
                && old[first].stands_for(line)
                && old[first].top == line.top
            {
                after += 1;
            }
            while after > 0 && continues(lines.len() - after) {
                after -= 1;
            }
            tail = firsts[firsts.len() - after..]
                .first()
                .copied()
                .unwrap_or(old.len());
            if let Some(line) = lines.get(lines.len() - after).filter(|_| after > 0) {
                let (from, to) = (old[tail].start, line.start);
                for run in &mut old[tail..] {
                    run.start = run.start - from + to;
                }
            }
        }
        let edited = before..lines.len() - after;
        let new = text.lines.runs(value, edited.clone());
        let replaced = old.drain(head..tail).collect();
        let runs = self.replace_runs(
            text.node,
            value,
            replaced,
            &new,
            &lines[edited],
            all,
            changes,
        )?;
        old.splice(head..head, runs);
        Some(old)
    }

    /// Publishes `new` runs in the place of `old` ones, in whose native nodes
    /// they live on: the nodes of runs that come again at either end, and then
    /// those between them one by one.
    #[expect(clippy::too_many_arguments, reason = "the two sides of an edit")]
    fn replace_runs(
        &mut self,
        node: SemanticNodeId,
        value: &str,
        mut old: Vec<PublishedRun>,
        new: &[SemanticTextRun],
        lines: &[SemanticTextLine],
        all: bool,
        changes: &mut TextChanges,
    ) -> Option<Vec<PublishedRun>> {
        let contents: Vec<_> = new.iter().map(|run| content(run, value)).collect();
        let before = old
            .iter()
            .zip(&contents)
            .take_while(|(old, content)| old.content == **content)
            .count();
        let after = old[before..]
            .iter()
            .rev()
            .zip(contents[before..].iter().rev())
            .take_while(|(old, content)| old.content == **content)
            .count();
        let (replaced, replacing) = (old.len() - after, new.len() - after);
        if replaced > replacing {
            for run in old.drain(replacing..replaced) {
                self.native_to_semantic.remove(&run.node);
            }
            changes.regrouped = true;
        }
        let mut ids: Vec<_> = old.iter().map(|run| run.node).collect();
        let added = replaced.min(replacing)..replacing;
        for index in added.clone() {
            ids.insert(index, self.native_id_for(node)?);
            changes.regrouped = true;
        }
        let mut old = old.into_iter();
        let mut line = 0;
        let mut runs = Vec::with_capacity(new.len());
        for (index, run) in new.iter().enumerate() {
            let old = if added.contains(&index) {
                None
            } else {
                old.next()
            };
            line += usize::from(run.starts_line);
            let continues = |index: usize| new.get(index).is_some_and(|run| !run.starts_line);
            let published = PublishedRun {
                node: ids[index],
                line: lines[line - 1].identity,
                content: contents[index],
                top: run.bounds.origin.y,
                previous_on_line: continues(index).then(|| ids[index - 1]),
                next_on_line: continues(index + 1).then(|| ids[index + 1]),
                start: run.range.start,
                lengths: run.characters.iter().map(|c| c.length).collect(),
            };
            if all || old.is_none_or(|old| !published.says_what(&old)) {
                changes
                    .nodes
                    .push((published.node, run_node(run, value, &published)));
            }
            runs.push(published);
        }
        Some(runs)
    }

    /// A new native node that stands for a part of `node`.
    fn native_id_for(&mut self, node: SemanticNodeId) -> Option<NodeId> {
        let native = NodeId(self.next_native_id);
        self.next_native_id = self.next_native_id.checked_add(1)?;
        self.native_to_semantic.insert(native, node);
        Some(native)
    }
}

/// Where each line starts among the runs.
fn starts_of_lines(runs: &[PublishedRun]) -> Vec<usize> {
    runs.iter()
        .enumerate()
        .filter(|(_, run)| run.previous_on_line.is_none())
        .map(|(index, _)| index)
        .collect()
}

/// A hash of what a native node says, except for its top and its links.
fn content(run: &SemanticTextRun, value: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    value[run.range.clone()].hash(&mut hasher);
    (run.direction == TextDirection::Rtl).hash(&mut hasher);
    run.word_starts.hash(&mut hasher);
    let bounds = run.bounds;
    [bounds.origin.x, bounds.size.width, bounds.size.height]
        .map(f32::to_bits)
        .hash(&mut hasher);
    for character in &run.characters {
        character.length.hash(&mut hasher);
        character.position.to_bits().hash(&mut hasher);
        character.width.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

fn run_node(run: &SemanticTextRun, value: &str, published: &PublishedRun) -> Node {
    let mut node = Node::new(AccessKitRole::TextRun);
    node.set_value(&value[run.range.clone()]);
    node.set_bounds(to_accesskit_rect(run.bounds, 1.));
    node.set_text_direction(match run.direction {
        TextDirection::Ltr => accesskit::TextDirection::LeftToRight,
        TextDirection::Rtl => accesskit::TextDirection::RightToLeft,
    });
    node.set_character_lengths(published.lengths.clone());
    node.set_character_positions(
        run.characters
            .iter()
            .map(|c| c.position)
            .collect::<Vec<_>>(),
    );
    node.set_character_widths(run.characters.iter().map(|c| c.width).collect::<Vec<_>>());
    node.set_word_starts(run.word_starts.as_slice());
    if let Some(previous) = published.previous_on_line {
        node.set_previous_on_line(previous);
    }
    if let Some(next) = published.next_on_line {
        node.set_next_on_line(next);
    }
    node
}

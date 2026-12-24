//! What a screen reader hears about, as `AccessibilityEvent`s.

use super::packet::Packet;

/// A change to report about one virtual view.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualEvent {
    pub node: i32,
    pub kind: VirtualEventKind,
}

/// Which part of a virtual view changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentChange {
    Subtree,
    Checked,
    Expanded,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VirtualEventKind {
    HoverEntered,
    HoverExited,
    AccessibilityFocused,
    AccessibilityFocusCleared,
    InputFocused,
    /// The user stepped a slider, or the focused item became selected.
    Selected {
        label: Option<String>,
    },
    ContentChanged(ContentChange),
    /// Logical pixels from the start of the content.
    Scrolled {
        horizontal: bool,
        position: i32,
        maximum: i32,
        items: Option<VisibleItems>,
    },
    /// Offsets count UTF-16 units.
    TextChanged {
        before: String,
        after: String,
        from: usize,
        removed: usize,
        added: usize,
    },
    TextSelectionChanged {
        text: String,
        base: i32,
        extent: i32,
    },
    /// A page with this name covers the view.
    PaneTitle(String),
    Clicked,
    LongClicked,
    /// Kotlin only tells systems before Android 9, where the tooltip is not
    /// part of the node.
    TooltipShown(String),
    /// Something to say that no node shows.
    Announced(String),
}

/// The items of a list on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleItems {
    pub count: usize,
    pub first: usize,
    pub last: usize,
}

/// `AccessibilityEvent.TYPE_*`. The first two are not events of their own.
mod types {
    pub(super) const PANE_TITLE: i32 = 0;
    pub(super) const ANNOUNCEMENT: i32 = -1;
    pub(super) const VIEW_CLICKED: i32 = 1;
    pub(super) const VIEW_LONG_CLICKED: i32 = 1 << 1;
    pub(super) const VIEW_SELECTED: i32 = 1 << 2;
    pub(super) const VIEW_FOCUSED: i32 = 1 << 3;
    pub(super) const VIEW_TEXT_CHANGED: i32 = 1 << 4;
    pub(super) const WINDOW_STATE_CHANGED: i32 = 1 << 5;
    pub(super) const VIEW_HOVER_ENTER: i32 = 1 << 7;
    pub(super) const VIEW_HOVER_EXIT: i32 = 1 << 8;
    pub(super) const WINDOW_CONTENT_CHANGED: i32 = 1 << 11;
    pub(super) const VIEW_SCROLLED: i32 = 1 << 12;
    pub(super) const VIEW_TEXT_SELECTION_CHANGED: i32 = 1 << 13;
    pub(super) const VIEW_ACCESSIBILITY_FOCUSED: i32 = 1 << 15;
    pub(super) const VIEW_ACCESSIBILITY_FOCUS_CLEARED: i32 = 1 << 16;
}

/// The fields of an `AccessibilityEvent` Kotlin sets; -1 leaves one alone.
struct Record<'a> {
    kind: i32,
    content_change: i32,
    from: i32,
    to: i32,
    items: i32,
    added: i32,
    removed: i32,
    /// Position and maximum of each axis.
    scroll: [i32; 4],
    text: Option<&'a str>,
    before: Option<&'a str>,
}

impl Record<'_> {
    const fn new(kind: i32) -> Self {
        Self {
            kind,
            content_change: 0,
            from: -1,
            to: -1,
            items: -1,
            added: -1,
            removed: -1,
            scroll: [-1; 4],
            text: None,
            before: None,
        }
    }
}

fn int(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

impl VirtualEventKind {
    fn record(&self) -> Record<'_> {
        match self {
            Self::HoverEntered => Record::new(types::VIEW_HOVER_ENTER),
            Self::HoverExited => Record::new(types::VIEW_HOVER_EXIT),
            Self::AccessibilityFocused => Record::new(types::VIEW_ACCESSIBILITY_FOCUSED),
            Self::AccessibilityFocusCleared => Record::new(types::VIEW_ACCESSIBILITY_FOCUS_CLEARED),
            Self::InputFocused => Record::new(types::VIEW_FOCUSED),
            Self::Selected { label } => Record {
                text: label.as_deref(),
                ..Record::new(types::VIEW_SELECTED)
            },
            Self::ContentChanged(change) => Record {
                content_change: match change {
                    ContentChange::Subtree => 1,
                    ContentChange::Checked => 1 << 13,
                    ContentChange::Expanded => 1 << 14,
                },
                ..Record::new(types::WINDOW_CONTENT_CHANGED)
            },
            &Self::Scrolled {
                horizontal,
                position,
                maximum,
                items,
            } => Record {
                scroll: if horizontal {
                    [position, maximum, -1, -1]
                } else {
                    [-1, -1, position, maximum]
                },
                items: items.map_or(-1, |items| int(items.count)),
                from: items.map_or(-1, |items| int(items.first)),
                to: items.map_or(-1, |items| int(items.last)),
                ..Record::new(types::VIEW_SCROLLED)
            },
            Self::TextChanged {
                before,
                after,
                from,
                removed,
                added,
            } => Record {
                from: int(*from),
                removed: int(*removed),
                added: int(*added),
                text: Some(after),
                before: Some(before),
                ..Record::new(types::VIEW_TEXT_CHANGED)
            },
            Self::TextSelectionChanged { text, base, extent } => Record {
                from: *base,
                to: *extent,
                items: int(units(text)),
                text: Some(text),
                ..Record::new(types::VIEW_TEXT_SELECTION_CHANGED)
            },
            Self::Clicked => Record::new(types::VIEW_CLICKED),
            Self::LongClicked => Record::new(types::VIEW_LONG_CLICKED),
            Self::TooltipShown(text) => Record {
                text: Some(text),
                ..Record::new(types::WINDOW_STATE_CHANGED)
            },
            Self::Announced(text) => Record {
                text: Some(text),
                ..Record::new(types::ANNOUNCEMENT)
            },
            Self::PaneTitle(title) => Record {
                text: Some(title),
                ..Record::new(types::PANE_TITLE)
            },
        }
    }
}

/// The events as Kotlin's `AccessibilityBridge` reads them.
#[must_use]
pub fn encode_events(events: &[VirtualEvent]) -> Vec<u8> {
    let mut packet = Packet::default();
    packet.count(events.len());
    for event in events {
        let record = event.kind.record();
        packet.int(event.node);
        packet.int(record.kind);
        packet.int(record.content_change);
        packet.int(record.from);
        packet.int(record.to);
        packet.int(record.items);
        packet.int(record.added);
        packet.int(record.removed);
        for value in record.scroll {
            packet.int(value);
        }
        packet.text(record.text);
        packet.text(record.before);
    }
    packet.into_bytes()
}

/// The part of a text that was replaced, or `None` when nothing was.
pub(super) fn text_change(before: &str, after: &str) -> Option<VirtualEventKind> {
    if before == after {
        return None;
    }
    let old: Vec<u16> = before.encode_utf16().collect();
    let new: Vec<u16> = after.encode_utf16().collect();
    let same = |(a, b): &(&u16, &u16)| a == b;
    let from = old.iter().zip(&new).take_while(same).count();
    let kept = old[from..]
        .iter()
        .rev()
        .zip(new[from..].iter().rev())
        .take_while(same)
        .count();
    Some(VirtualEventKind::TextChanged {
        before: before.to_owned(),
        after: after.to_owned(),
        from,
        removed: old.len() - from - kept,
        added: new.len() - from - kept,
    })
}

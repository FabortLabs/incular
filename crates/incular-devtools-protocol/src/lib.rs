//! Typed, versioned wire protocol between a running Incular application (the
//! *target*) and Incular DevTools.
//!
//! The default wire protocol intentionally depends only on `serde`: it must stay usable by
//! the standalone DevTools UI, the in-target agent, and offline tooling
//! without pulling in the framework runtime or renderer.

use serde::{Deserialize, Serialize};

pub mod automation;
pub mod http_activity;
#[cfg(all(feature = "local-discovery", not(target_arch = "wasm32")))]
pub mod local_discovery;
pub mod mobile;
pub mod relay;

/// Oldest wire protocol that remains compatible with this implementation.
/// Protocol 2 only adds typed property-edit requests, so protocol 1 clients
/// can continue to inspect a protocol 2 target.
pub const MIN_SUPPORTED_PROTOCOL_VERSION: u32 = 1;

/// Current wire protocol version. Protocol 3 adds read-only runtime, semantics,
/// layer and work-count inspection, rectangle highlighting, and session
/// take-over. Protocol 4 adds editor metadata on [`DebugProperty`] (`options`,
/// `min`, `max`, `step`) and [`DebugOption::PerformanceOverlay`]; all additions
/// decode with defaults on older peers. [`MemorySnapshot`] later gained process
/// totals and per-owner buckets without a version change: they are optional
/// fields an older peer omits or ignores. Protocol 5 adds on-demand widget
/// ancestry and immediate-child inspection, without a tree subscription.
/// Protocol 6 adds named service extensions and their events.
pub const PROTOCOL_VERSION: u32 = 6;

/// DevTools implementation version carried in the handshake for diagnostics.
pub const DEVTOOLS_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerKind {
    Target,
    Devtools,
}

/// First message sent by either side after the WebSocket opens. The target
/// validates `auth_token` against its random session token before accepting
/// any further frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol_version: u32,
    pub devtools_version: String,
    pub kind: PeerKind,
    pub auth_token: String,
    /// Ask the target to end its active DevTools session in favour of this
    /// client. Without it a second client receives [`ErrorCode::SessionBusy`].
    #[serde(default)]
    pub take_over: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ProtocolVersionMismatch,
    Unauthorized,
    UnknownId,
    StaleId,
    Unsupported,
    InvalidRequest,
    InternalError,
    /// Another DevTools window is already inspecting this target.
    SessionBusy,
}

// ---------------------------------------------------------------------------
// Opaque identifiers: raw arena indices and pointers never cross the wire.
// The generation field lets targets reject ids whose retained object was
// destroyed and whose slot was reused.
// ---------------------------------------------------------------------------

macro_rules! opaque_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name {
            index: u64,
            generation: u64,
        }
        impl $name {
            pub const fn new(index: u64, generation: u64) -> Self {
                Self { index, generation }
            }
            pub const fn index(&self) -> u64 {
                self.index
            }
            pub const fn generation(&self) -> u64 {
                self.generation
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(
                    f,
                    "{}:{}:{}",
                    stringify!($name),
                    self.index,
                    self.generation
                )
            }
        }
    };
}

opaque_id!(DevWindowId);
opaque_id!(DevWidgetId);
opaque_id!(DevRenderId);
opaque_id!(DevLayerId);
opaque_id!(DevSemanticsId);
opaque_id!(DevSignalId);

impl DevWidgetId {
    /// Encodes a live tree and its arena address in the existing two-field
    /// token. The low halves remain the local slot and generation.
    #[must_use]
    pub const fn from_retained_tree(tree: u64, slot: u32, generation: u32) -> Self {
        let high_half = !(u32::MAX as u64);
        Self::new(
            (tree << 32) | slot as u64,
            (tree & high_half) | generation as u64,
        )
    }

    /// Recovers the owning tree, local slot and generation for the target.
    #[must_use]
    pub const fn retained_tree_parts(self) -> (u64, u32, u32) {
        let high_half = !(u32::MAX as u64);
        let tree = (self.index >> 32) | (self.generation & high_half);
        (tree, self.arena_slot(), self.generation as u32)
    }

    /// Local display label only; use the whole token when identifying a
    /// widget. This also displays an unscoped legacy token's slot correctly.
    #[must_use]
    pub const fn arena_slot(self) -> u32 {
        self.index as u32
    }
}

// ---------------------------------------------------------------------------
// Structured diagnostic values (closed set; no arbitrary JSON).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugValue {
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    /// Truncated string content; sensitive sources become [`Self::Redacted`].
    Str(String),
    Color(u8, u8, u8, u8),
    Enum(String),
    Size([f32; 2]),
    Offset([f32; 2]),
    Rect([f32; 4]),
    Insets([f32; 4]),
    Constraints {
        min_width: f32,
        /// JSON `null` represents an unbounded maximum, including in messages
        /// emitted by older targets through serde's non-finite float encoding.
        #[serde(with = "unbounded_maximum")]
        max_width: f32,
        min_height: f32,
        #[serde(with = "unbounded_maximum")]
        max_height: f32,
    },
    Optional(Option<Box<DebugValue>>),
    List(Vec<DebugValue>),
    Redacted,
}

mod animation_speed_payload {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Payload {
        scale: f32,
    }

    pub(super) fn serialize<S: Serializer>(scale: &f32, serializer: S) -> Result<S::Ok, S::Error> {
        Payload { scale: *scale }.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
        Payload::deserialize(deserializer).map(|payload| payload.scale)
    }
}

mod profiler_mode_payload {
    use super::DevtoolsProfilerMode;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Payload {
        mode: DevtoolsProfilerMode,
    }

    pub(super) fn serialize<S: Serializer>(
        mode: &DevtoolsProfilerMode,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Payload { mode: *mode }.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<DevtoolsProfilerMode, D::Error> {
        Payload::deserialize(deserializer).map(|payload| payload.mode)
    }
}

mod unbounded_maximum {
    use serde::{Deserialize, Deserializer, Serializer, ser::Error};

    pub fn serialize<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
        if value.is_finite() {
            serializer.serialize_f32(*value)
        } else if *value == f32::INFINITY {
            serializer.serialize_none()
        } else {
            Err(S::Error::custom(
                "constraint maximum must be finite or positive infinity",
            ))
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
        Option::<f32>::deserialize(deserializer).map(|maximum| maximum.unwrap_or(f32::INFINITY))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DebugProperty {
    pub name: String,
    pub value: DebugValue,
    /// `DEV OVERRIDE` active for this property.
    #[serde(default)]
    pub overridden: bool,
    #[serde(default)]
    pub editable: bool,
    /// Allowed values for an editable [`DebugValue::Enum`] property (protocol 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Inclusive lower bound for an editable numeric property (protocol 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Inclusive upper bound for an editable numeric property (protocol 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Suggested increment for drag or arrow-key edits (protocol 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyChange {
    pub name: String,
    pub old: Option<DebugValue>,
    pub new: Option<DebugValue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum InvalidationReason {
    SignalWrite {
        signal: DevSignalId,
        name: String,
        old: Option<String>,
        new: Option<String>,
    },
    ParentReconciliation {
        changed: Vec<PropertyChange>,
    },
    WidgetConfigurationChanged,
    EnvironmentChanged {
        field: String,
        old: Option<String>,
        new: Option<String>,
    },
    LocaleChanged,
    WindowMetricsChanged,
    ConstraintsChanged,
    Animation,
    TaskCompletion,
    Navigation,
    Restoration,
    ManualInvalidation,
    Mounted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

// ---------------------------------------------------------------------------
// Widget tree snapshot + incremental deltas.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetNode {
    pub id: DevWidgetId,
    pub parent: Option<DevWidgetId>,
    pub type_name: String,
    pub key: Option<String>,
    /// Short label for Text-like leaves (truncated; sensitive → redacted).
    pub label: Option<String>,
    pub child_ids: Vec<DevWidgetId>,
    /// Bumped whenever inspected configuration changes; deltas compare this
    /// instead of resending unchanged subtrees.
    pub revision: u64,
}

/// Compact identity and display data for a live widget in a hierarchy query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorNode {
    pub id: DevWidgetId,
    pub type_name: String,
    pub key: Option<String>,
    /// Short label for Text-like leaves (truncated; sensitive → redacted).
    pub label: Option<String>,
}

/// One step on a root-to-selection path, including its direct siblings at
/// the next depth so the client need not load their descendants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorPathNode {
    pub node: InspectorNode,
    pub children: Vec<InspectorNode>,
    /// Index of the next step in `children`; absent at the selected node.
    pub child_index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TreeDelta {
    Snapshot {
        window: DevWindowId,
        root: Box<WidgetNode>,
        nodes: Vec<WidgetNode>,
        truncated: bool,
    },
    Insert {
        node: Box<WidgetNode>,
    },
    Remove {
        id: DevWidgetId,
    },
    Move {
        id: DevWidgetId,
        parent: DevWidgetId,
        position: usize,
    },
    Update {
        node: Box<WidgetNode>,
    },
}

// ---------------------------------------------------------------------------
// Details, telemetry, signals.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementState {
    pub mount_generation: u64,
    pub builds: u64,
    pub layouts: u64,
    pub paints: u64,
    pub composites: u64,
    pub semantic_updates: u64,
    pub constraints: Option<DebugValue>,
    pub size: Option<[f32; 2]>,
    pub offset: Option<[f32; 2]>,
    pub world_bounds: Option<[f32; 4]>,
    /// Resolved retained baseline, when this render object establishes one.
    #[serde(default)]
    pub baseline: Option<f32>,
    /// The actual rectangular clip used by a retained clip layer, expressed
    /// in the same target coordinate space as `world_bounds`.
    #[serde(default)]
    pub clip: Option<[f32; 4]>,
}

/// Read-only geometry captured from the retained layout result.  This is a
/// snapshot, never a handle to a mutable render object; DevTools must not run
/// layout again merely to answer an inspection request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutInspection {
    pub node: DevWidgetId,
    pub parent: Option<DevWidgetId>,
    pub incoming_constraints: Option<DebugValue>,
    pub resolved_size: [f32; 2],
    pub local_offset: [f32; 2],
    /// Kurbo affine coefficients `[xx, yx, xy, yy, dx, dy]`.
    pub local_transform: [f32; 6],
    /// Retained world transform, expressed using Kurbo's coefficients.
    pub world_transform: [f32; 6],
    pub world_bounds: [f32; 4],
    pub content_bounds: [f32; 4],
    pub padding: Option<[f32; 4]>,
    pub clip: Option<[f32; 4]>,
    pub baseline: Option<f32>,
    /// The applied flex slot, if this node participates directly in a flex
    /// parent's layout. Ordinary nested boxes do not inherit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_flex: Option<FlexParentData>,
    pub details: LayoutDetails,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlexParentData {
    pub factor: u32,
    pub fit: FlexParentFit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlexParentFit {
    Tight,
    Loose,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutHistoryEntry {
    pub sequence: u64,
    pub old_constraints: Option<DebugValue>,
    pub new_constraints: DebugValue,
    pub old_size: [f32; 2],
    pub new_size: [f32; 2],
    pub cause: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkReasons {
    pub layout: Option<String>,
    pub paint: Option<String>,
    pub composite: Option<String>,
}

/// Layout-strategy-specific, compact inspection data.  Every coordinate and
/// allocation comes from the completed retained layout pass; the DevTools UI
/// only visualizes this data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum LayoutDetails {
    Box,
    Flex {
        axis: String,
        available_main: Option<f32>,
        non_flex_extent: f32,
        flexible_extent: f32,
        used_extent: f32,
        remaining_extent: f32,
        overflow: f32,
        children: Vec<FlexChildInspection>,
    },
    Stack {
        alignment: [f32; 2],
        indexed_active: Option<usize>,
        children: Vec<StackChildInspection>,
    },
    Positioned {
        left: Option<f32>,
        right: Option<f32>,
        top: Option<f32>,
        bottom: Option<f32>,
        width: Option<f32>,
        height: Option<f32>,
    },
    Transform {
        matrix: [f32; 6],
        determinant: f32,
        invertible: bool,
    },
    Fitted {
        fit: String,
        alignment: [f32; 2],
        source_size: Option<[f32; 2]>,
        destination_size: [f32; 2],
        matrix: [f32; 6],
        determinant: f32,
        invertible: bool,
    },
    Scroll {
        axis: String,
        viewport_extent: f32,
        content_extent: f32,
        offset: f32,
        min_scroll: f32,
        max_scroll: f32,
    },
    LazyViewport {
        item_count: usize,
        materialized_start: usize,
        materialized_end: usize,
        materialized_items: usize,
        viewport_extent: f32,
        cache_extent: f32,
        scroll_offset: f32,
    },
    Text {
        text_length: usize,
        max_lines: Option<usize>,
        overflow: String,
        line_count: Option<usize>,
    },
    Custom {
        layout_kind: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlexChildInspection {
    pub node: DevWidgetId,
    pub index: usize,
    pub type_name: String,
    pub size: [f32; 2],
    pub offset: [f32; 2],
    pub flex: Option<u32>,
    pub fit: Option<String>,
    /// The actual max constraint delivered to this child in the main axis.
    pub allocated_main_extent: Option<f32>,
    pub actual_main_extent: f32,
    pub cross_extent: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StackChildInspection {
    pub node: DevWidgetId,
    pub index: usize,
    pub type_name: String,
    pub bounds: [f32; 4],
    pub painted: bool,
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub top: Option<f32>,
    pub bottom: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeDetails {
    pub id: DevWidgetId,
    pub window: DevWindowId,
    pub type_name: String,
    pub key: Option<String>,
    pub state: ElementState,
    /// Exact retained layout state for the selected node.  This is optional
    /// only for compatibility with targets that cannot expose a live render.
    #[serde(default)]
    pub layout: Option<LayoutInspection>,
    /// Last relevant retained geometry changes, populated only while Deep
    /// capture is active and bounded by the target.
    #[serde(default)]
    pub layout_history: Vec<LayoutHistoryEntry>,
    #[serde(default)]
    pub work_reasons: WorkReasons,
    pub properties: Vec<DebugProperty>,
    /// Bounded diff captured from the last compatible widget configuration
    /// update. It uses only curated inspectable properties.
    #[serde(default)]
    pub property_changes: Vec<PropertyChange>,
    /// Bounded coalesced invalidations observed before this selected node's
    /// next BUILD. `invalidation` remains the latest cause for compatibility.
    #[serde(default)]
    pub invalidation_causes: Vec<InvalidationReason>,
    /// Debug-visible signals this live element actually consumed during its
    /// current reactive subscription. Stale/unmounted entries are omitted.
    #[serde(default)]
    pub consumed_signals: Vec<DevSignalId>,
    pub invalidation: Option<InvalidationReason>,
    pub render: Option<DevRenderId>,
    pub semantics: Option<DevSemanticsId>,
    pub source: Option<SourceLocation>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameTimingsWire {
    pub event_processing: u32,
    pub runtime_messages: u32,
    pub build: u32,
    pub layout: u32,
    pub composite: u32,
    pub semantics: u32,
    pub paint: u32,
    pub cpu_total: u32,
    pub prepare: u32,
    pub encode: u32,
    pub submit: u32,
    /// GPU main-pass time in microseconds when timestamp queries resolve.
    pub gpu_us: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameRecordEvent {
    pub window: DevWindowId,
    pub frame: u64,
    pub timings: FrameTimingsWire,
    /// Actual monitor-derived CPU frame budget when the platform exposes a
    /// refresh rate. `None` means the target cannot report one.
    #[serde(default)]
    pub budget_us: Option<u32>,
    pub over_budget: bool,
    pub draw_calls: u32,
    pub instances: u32,
    pub upload_bytes: u64,
    pub pipelines_created: u32,
    /// The frame's draw calls by what they drew. Targets that predate it
    /// send none, which reads as all zero.
    #[serde(default)]
    pub draw_breakdown: DrawBreakdownWire,
    /// The pictures that started the most draws, most first. Targets that
    /// predate it, or do not attribute draws, send none.
    #[serde(default)]
    pub draw_sources: Vec<DrawSourceWire>,
}

/// One retained picture's share of a frame's draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawSourceWire {
    /// The widget that paints the picture, when one is mounted.
    pub widget: Option<DevWidgetId>,
    /// Draw batches the picture started: draws that joined a batch an
    /// earlier picture started are not counted again.
    pub draws: u32,
}

/// One frame's draw calls by what they drew, and the instances the
/// instanced kinds drew with them: many instances per draw is batching at
/// work, one per draw is a batch broken by what was painted in between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawBreakdownWire {
    pub rectangles: u32,
    pub rounded_rects: u32,
    pub text: u32,
    pub images: u32,
    pub paths: u32,
    /// Stencil masks for rounded-rectangle and path clips.
    pub clip_masks: u32,
    /// Layers composited from textures of their own: opacity and effect
    /// groups, retained layer images, shadows and blend modes.
    pub layers: u32,
    /// Blur and filter passes, backdrop captures and presentation.
    pub effects: u32,
    pub rectangle_instances: u32,
    pub rounded_rect_instances: u32,
    pub glyph_instances: u32,
    pub image_instances: u32,
}

impl DrawBreakdownWire {
    /// Every draw counted.
    #[must_use]
    pub const fn total(&self) -> u32 {
        self.rectangles
            + self.rounded_rects
            + self.text
            + self.images
            + self.paths
            + self.clip_masks
            + self.layers
            + self.effects
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevtoolsProfilerMode {
    #[default]
    Basic,
    Performance,
    Deep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TracePhase {
    Build,
    Layout,
    Paint,
    Semantics,
    Composite,
}

/// One real, hierarchical per-node timing recorded only in Deep mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceEvent {
    pub node: DevWidgetId,
    pub phase: TracePhase,
    pub parent: Option<u32>,
    pub start_us: u32,
    pub duration_us: u32,
}

/// Bounded trace batch for one target/window frame. `truncated` and
/// `dropped_events` make partial data impossible to mistake for a full trace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeepFrameTrace {
    pub window: DevWindowId,
    pub frame: u64,
    pub events: Vec<TraceEvent>,
    pub truncated: bool,
    pub dropped_events: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResourceCounts {
    pub elements: usize,
    pub render_objects: usize,
    pub layers: usize,
    pub semantics_nodes: usize,
    pub signals: usize,
    pub tasks_active: usize,
    pub glyph_atlas_pages: usize,
    pub image_resources: usize,
    pub gradient_resources: usize,
    pub path_meshes: usize,
    pub offscreen_bytes: usize,
    pub effect_cached_bytes: usize,
    pub rss_mb: usize,
}

/// Process-level memory totals in a [`MemorySnapshot`]. Zero or `None` means
/// the target could not measure that value on its platform.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessMemory {
    /// Memory committed to this process alone (Windows private bytes, Linux
    /// anonymous resident plus swap, the physical footprint on macOS and
    /// iOS). On integrated GPUs this includes textures, which live in system
    /// RAM.
    pub private_bytes: u64,
    /// Physical memory currently mapped (working set / RSS).
    pub resident_bytes: u64,
    pub peak_resident_bytes: u64,
    /// Live Rust heap bytes, when the application installed
    /// `incular::core::memory::CountingAllocator` as its global allocator.
    pub heap_live_bytes: Option<u64>,
    pub heap_peak_bytes: Option<u64>,
    pub heap_live_allocations: Option<u64>,
    /// Bytes in live GPU allocations, when the backend reports its
    /// allocator (Direct3D 12 and Vulkan).
    pub gpu_allocated_bytes: Option<u64>,
    /// Bytes in the GPU memory blocks holding those allocations, including
    /// unused and fragmented space.
    pub gpu_reserved_bytes: Option<u64>,
    pub gpu_blocks: u64,
}

/// One named consumer of memory in a [`MemorySnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryBucket {
    /// Which accounting the bucket belongs to; buckets of one group add up
    /// to that group's total and never overlap each other. Buckets of
    /// different groups can describe the same bytes from another angle.
    pub group: String,
    pub name: String,
    pub bytes: u64,
    /// Resources (textures, buffers, cache entries) behind `bytes`.
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemorySnapshot {
    pub label: String,
    pub counts: ResourceCounts,
    /// Process, heap and GPU allocator totals. Default from older targets.
    #[serde(default)]
    pub process: ProcessMemory,
    /// What holds the memory, by group and owner, largest first within a
    /// group. Empty from older targets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buckets: Vec<MemoryBucket>,
}

/// [`MemoryBucket::group`] values a target reports.
pub mod memory_groups {
    /// Live GPU allocations by resource label, from the backend allocator.
    pub const GPU_ALLOCATIONS: &str = "GPU allocations";
    /// What each renderer cache retains (nominal texel and buffer bytes).
    pub const RENDERER: &str = "Renderer caches";
    /// The largest retained layer textures, one bucket per layer.
    pub const LAYERS: &str = "Largest layer textures";
    /// Process heap owners the framework can attribute.
    pub const CPU: &str = "CPU";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalSummary {
    pub id: DevSignalId,
    pub name: Option<String>,
    pub type_name: String,
    /// Monotonic value generation; increments only after a real signal write.
    #[serde(default)]
    pub generation: u64,
    pub write_count: u64,
    pub subscriber_count: usize,
    pub last_write_summary: Option<String>,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalSubscriber {
    pub signal: DevSignalId,
    pub element: DevWidgetId,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugOption {
    LayoutBounds,
    LayoutBoundsSubtree,
    LayoutBoundsWholeWindow,
    PaddingContent,
    Baselines,
    Clips,
    HitTestRegions,
    SemanticsBounds,
    ScrollViewports,
    LayerBoundaries,
    RepaintRainbow,
    FlashRebuilds,
    HighlightBuild,
    HighlightLayout,
    HighlightPaint,
    HighlightSemantics,
    HighlightComposite,
    HighlightOversizedImages,
    /// In-app frame-time graph drawn in the window's top-right (protocol 4).
    PerformanceOverlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    TextLayouts,
    GlyphAtlas,
    Images,
    Paths,
    Gradients,
    Offscreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditableValue {
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    Str(String),
    Color(u8, u8, u8, u8),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CacheReport {
    pub which: CacheKind,
    pub entries: usize,
    pub hits: u64,
    pub misses: u64,
}

// ---------------------------------------------------------------------------
// Envelope: requests, responses, target events.
// ---------------------------------------------------------------------------

/// DevTools → target. Every request produces exactly one
/// [`ResponsePayload`] correlated by `request_id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "method")]
pub enum RequestMethod {
    GetTargetInfo,
    /// Calls a named extension, such as `ext.flutter.debugPaint`, with string
    /// parameters. One that rebuilds the application answers with the frame
    /// that shows the result.
    CallServiceExtension {
        name: String,
        #[serde(default)]
        parameters: std::collections::BTreeMap<String, String>,
    },
    GetWidgetTree {
        window: DevWindowId,
    },
    /// Root-to-selection path over the actual retained element hierarchy.
    GetParentChain {
        window: DevWindowId,
        id: DevWidgetId,
    },
    /// Immediate inspector-visible children in retained sibling order.
    GetChildren {
        window: DevWindowId,
        id: DevWidgetId,
    },
    GetNodeDetails {
        id: DevWidgetId,
    },
    EditProperty {
        id: DevWidgetId,
        name: String,
        value: DebugValue,
    },
    StartInspectMode {
        window: DevWindowId,
    },
    StopInspectMode {
        window: DevWindowId,
    },
    HighlightNode {
        window: DevWindowId,
        id: Option<DevWidgetId>,
    },
    SetDebugOption {
        name: DebugOption,
        enabled: bool,
    },
    SetProfilerMode {
        mode: DevtoolsProfilerMode,
    },
    StartRecording,
    StopRecording,
    TakeMemorySnapshot {
        label: String,
    },
    ListSignals,
    GetSignalSubscribers {
        id: DevSignalId,
    },
    EditSignal {
        id: DevSignalId,
        value: EditableValue,
    },
    ResetOverrides,
    ClearCache {
        which: CacheKind,
    },
    SetAnimationSpeed {
        scale: f32,
    },
    /// Cumulative text, widget pipeline, semantics and compositor counters.
    GetRuntimeDiagnostics {
        window: DevWindowId,
    },
    /// Bounded snapshot of the platform-neutral semantics tree.
    GetSemanticsTree {
        window: DevWindowId,
    },
    /// Bounded snapshot of the retained compositor layer tree.
    GetLayerTree {
        window: DevWindowId,
    },
    /// Per-element work counters ranked by build count (`limit` <= 200).
    GetWorkCounts {
        window: DevWindowId,
        limit: u32,
    },
    /// Draws (or with `None` clears) a selection overlay over a window-space
    /// rectangle `[x, y, width, height]`.
    HighlightRect {
        window: DevWindowId,
        rect: Option<[f32; 4]>,
    },
}

/// Retained widget pipeline counters; cumulative since process start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetPipelineCounters {
    pub mounts: u64,
    pub unmounts: u64,
    pub rebuilds: u64,
    pub layouts: u64,
    pub paints: u64,
    pub composites: u64,
    pub animation_ticks: u64,
    pub scroll_offset_updates: u64,
    pub reconciliation_fast_paths: u64,
    pub layout_cache_hits: u64,
    pub display_lists_reused: u64,
    pub compositor_only_updates: u64,
    pub lazy_layouts: u64,
    pub items_built: u64,
    pub items_reused: u64,
    pub child_list_scans: u64,
    pub identical_child_bailouts: u64,
    pub elements_created: u64,
    pub elements_removed: u64,
    pub elements_moved: u64,
    pub dirty_requests: u64,
    pub dirty_queue_deduplicated: u64,
    pub elements_total: u64,
    pub render_objects_total: u64,
    pub layers_total: u64,
}

/// Mirror of the text engine's cache diagnostics (cumulative).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextCacheCounters {
    pub layouts_requested: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub font_resolution_requests: u64,
    pub font_resolution_cache_hits: u64,
    pub font_resolution_cache_misses: u64,
    pub coverage_queries: u64,
    pub fallback_runs: u64,
    pub fallback_fonts_used: u64,
    pub missing_clusters: u64,
    pub shaping_runs: u64,
    pub paragraphs_considered: u64,
    pub paragraphs_reshaped: u64,
    pub parley_layouts_reused: u64,
    pub documents_composed: u64,
    pub documents_reused: u64,
    pub width_reuses: u64,
    pub cache_growths: u64,
    pub cache_shrinks: u64,
    pub paragraphs_carried: u64,
    pub shapes_reused: u64,
}

/// Semantics tree counters (`nodes` is the live node count; others cumulative).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SemanticsCounters {
    pub nodes: u64,
    pub nodes_created: u64,
    pub nodes_removed: u64,
    pub nodes_updated: u64,
    pub property_updates: u64,
    pub geometry_updates: u64,
    pub native_updates: u64,
    pub actions_received: u64,
    pub revisions: u64,
}

/// Compositor counters (`layers` is cumulative picture layers created).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompositorCounters {
    pub layers: u64,
    pub picture_layers_repainted: u64,
    pub transform_updates: u64,
    pub clip_updates: u64,
    pub layers_culled: u64,
    pub opacity_updates: u64,
    pub leader_publish_passes: u64,
    pub leaders_published: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeDiagnosticsWire {
    pub widgets: WidgetPipelineCounters,
    pub text: TextCacheCounters,
    pub semantics: SemanticsCounters,
    pub compositor: CompositorCounters,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SemanticsNodeWire {
    pub id: u64,
    pub parent: Option<u64>,
    pub children: Vec<u64>,
    pub role: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub description: Option<String>,
    pub bounds: [f32; 4],
    /// Names of the state flags that are set.
    pub flags: Vec<String>,
    pub actions: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerNodeWire {
    pub id: u64,
    pub parent: Option<u64>,
    pub children: Vec<u64>,
    pub kind: String,
    pub summary: String,
    pub bounds: Option<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkCountEntry {
    pub id: DevWidgetId,
    pub type_name: String,
    #[serde(default)]
    pub builds: u64,
    #[serde(default)]
    pub layouts: u64,
    #[serde(default)]
    pub paints: u64,
    #[serde(default)]
    pub semantics: u64,
    #[serde(default)]
    pub composites: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum ResponsePayload {
    Ok,
    /// The JSON object a service extension answered with, as text.
    ServiceExtension {
        json: String,
    },
    TargetInfo(Box<TargetInfo>),
    WidgetTree {
        deltas: Vec<TreeDelta>,
        tree_revision: u64,
    },
    ParentChain {
        path: Vec<InspectorPathNode>,
    },
    Children {
        nodes: Vec<InspectorNode>,
    },
    NodeDetails(Box<NodeDetails>),
    RecordingStarted,
    RecordingStopped {
        frames: u64,
    },
    MemorySnapshot(Box<MemorySnapshot>),
    Signals {
        signals: Vec<SignalSummary>,
    },
    SignalSubscribers {
        subscribers: Vec<SignalSubscriber>,
    },
    Edited,
    OverridesReset,
    CacheCleared(CacheReport),
    /// Encoded as `{"scale": f32}`: an internally tagged enum cannot carry
    /// a bare number, so the plain newtype form never serialized.
    AnimationSpeedSet(#[serde(with = "animation_speed_payload")] f32),
    /// Encoded as `{"mode": …}` for the same reason as `AnimationSpeedSet`.
    ProfilerModeSet(#[serde(with = "profiler_mode_payload")] DevtoolsProfilerMode),
    RuntimeDiagnostics(Box<RuntimeDiagnosticsWire>),
    SemanticsTree {
        window: DevWindowId,
        nodes: Vec<SemanticsNodeWire>,
        truncated: bool,
    },
    LayerTree {
        window: DevWindowId,
        layers: Vec<LayerNodeWire>,
        truncated: bool,
    },
    WorkCounts {
        window: DevWindowId,
        entries: Vec<WorkCountEntry>,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
}

/// Target → DevTools unsolicited events (bounded queues apply upstream).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "event")]
pub enum TargetEvent {
    /// Incremental retained-tree update for a window that the client has
    /// explicitly inspected. Targets never serialize these while no client
    /// has subscribed to a tree.
    WidgetTreeDeltas {
        window: DevWindowId,
        deltas: Vec<TreeDelta>,
        tree_revision: u64,
    },
    FrameRecord(FrameRecordEvent),
    DeepTrace(DeepFrameTrace),
    WidgetSelectedByUser {
        window: DevWindowId,
        id: DevWidgetId,
    },
    Log {
        level: String,
        target: String,
        message: String,
    },
    WindowsChanged,
    DroppedTelemetry {
        count: u64,
    },
    InspectModeEnded {
        window: DevWindowId,
    },
    /// Something a service extension announced, such as a changed value.
    ServiceEvent {
        kind: String,
        /// The event's JSON object, as text.
        json: String,
    },
}

/// One wire frame after the handshake.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum Message {
    Request {
        request_id: u64,
        body: RequestMethod,
    },
    Response {
        request_id: u64,
        payload: Result<ResponsePayload, ErrorCode>,
    },
    Event(TargetEvent),
    /// Human-readable rejection during handshake; the peer closes after.
    Rejection {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TargetInfo {
    pub protocol_version: u32,
    pub framework_version: String,
    pub pid: u32,
    pub executable: String,
    pub platform: String,
    pub windows: Vec<WindowSummary>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSummary {
    pub id: DevWindowId,
    pub title: String,
    pub logical_size: [f32; 2],
    pub scale_factor: f64,
}

/// Per-user discovery record written by devtools-enabled targets so the
/// DevTools launcher can list running applications without port scanning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiscoveryRecord {
    pub pid: u32,
    pub app_name: String,
    pub port: u16,
    /// Session token; the discovery file lives in a user-only directory, and
    /// DevTools still authenticates over the socket before any data flows.
    pub auth_token: String,
    pub started_unix_ms: u64,
    pub protocol_version: u32,
}

/// Validates a handshake from the *other* side. Targets call this with the
/// client hello (expecting [`PeerKind::Devtools`]) and vice versa.
pub fn check_hello(
    hello: &Hello,
    expected_kind: PeerKind,
    expected_token: Option<&str>,
) -> Result<(), ErrorCode> {
    if !(MIN_SUPPORTED_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&hello.protocol_version) {
        return Err(ErrorCode::ProtocolVersionMismatch);
    }
    if let Some(token) = expected_token {
        // Constant-time-ish comparison: equal-length early exit leaks only
        // length, which the wire already reveals.
        if !token_eq(&hello.auth_token, token) {
            return Err(ErrorCode::Unauthorized);
        }
    }
    if hello.kind != expected_kind {
        return Err(ErrorCode::InvalidRequest);
    }
    Ok(())
}

fn token_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

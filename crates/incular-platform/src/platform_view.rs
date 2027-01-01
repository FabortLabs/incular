//! Flutter's platform views (`services/platform_views.dart` and
//! `rendering/platform_view.dart`): native views, such as a map, a web view
//! or a camera preview, that a host shows inside an Incular layout.
//!
//! The portable half lives here: view identities, the commands the runtime
//! sends to a host, and what a host can do with them. Incular reserves the
//! view's layout and hit-test area and forwards pointers into it; the host
//! creates, positions and composites the native view.
//!
//! What cannot be composited on WGPU: Flutter's engine either renders a
//! native view into a texture that it draws in the layer tree (Android
//! virtual displays and texture layers) or splits its own output into
//! overlay surfaces above and below each native view (hybrid composition on
//! Android and iOS). Incular's WGPU renderer has neither: it owns one
//! surface per window and cannot sample another process's or toolkit's
//! pixels. A host that supports platform views can therefore only place a
//! native view above the Incular surface ([`PlatformViewCompositing::AboveSurface`]):
//! Incular content painted over the view's area stays hidden behind it,
//! clips and transforms other than translation are reduced to the view's
//! visible bounds, and opacity and filters do not apply. The Android, iOS,
//! macOS and browser hosts place views this way. Windows and Linux report
//! [`PlatformViewCompositing::Unsupported`].

use crate::{PlatformOperationError, PlatformOperationErrorKind};
use incular_config::TextDirection;
use incular_core::{IdGenerator, Offset, PointerDeviceKind, PointerPhase, Rect};

/// Flutter's platform view `id`: identifies one native view between the
/// framework and the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlatformViewId(pub u64);

static NEXT_PLATFORM_VIEW_ID: IdGenerator = IdGenerator::starting_at(0);

/// Flutter `PlatformViewsRegistry.getNextPlatformViewId`: a process-unique
/// identity for a new platform view, counting from 0.
#[must_use]
pub fn next_platform_view_id() -> PlatformViewId {
    PlatformViewId(NEXT_PLATFORM_VIEW_ID.next())
}

/// How a host can composite platform views with the Incular surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlatformViewCompositing {
    /// The host shows no native views. It answers each creation with an
    /// error ([`PlatformViewCommand::unsupported_on`]), and the view's area
    /// stays empty. Windows and Linux do this.
    #[default]
    Unsupported,
    /// The host places each native view above the Incular surface at its
    /// reported bounds. Incular content cannot cover it, and only the
    /// visible bounds of clips apply. See the module documentation.
    AboveSurface,
}

/// One pointer event forwarded to a native view, in the view's logical
/// coordinates (Flutter's `AndroidMotionEvent` and the `touch` message).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlatformViewPointerEvent {
    /// Stable for the duration of one pointer sequence.
    pub pointer: u64,
    /// The device category.
    pub kind: PointerDeviceKind,
    /// The phase.
    pub phase: PointerPhase,
    /// Position relative to the view's top-left corner.
    pub local_position: Offset,
    /// Flutter-compatible button mask.
    pub buttons: u32,
    /// The host's number for the sample, or zero for one the framework made.
    pub embedder_id: u64,
}

/// The host operation that failed during an embedded-view focus change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformViewFocusOperation {
    ClearFocus,
    SetTextInputClient,
}

/// An embedded-view focus failure with its framework context preserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformViewFocusError {
    pub id: PlatformViewId,
    pub operation: PlatformViewFocusOperation,
    pub context: &'static str,
    pub error: PlatformOperationError,
}

/// A native host rejected creation before installing a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformViewCreationError {
    pub id: PlatformViewId,
    pub error: PlatformOperationError,
}

/// Events reported by a host that embeds native platform views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformViewHostEvent {
    /// The host finished creating this previously requested view.
    Created(PlatformViewId),
    /// The requested view was not installed. The host owns any cleanup
    /// of native resources it provisionally allocated for this request.
    CreationFailed(PlatformViewCreationError),
    /// The native view took input focus (`flutter/platform_views.viewFocused`).
    Focused(PlatformViewId),
    /// A host replied with an error to ClearFocus or SetTextInputClient.
    FocusFailed {
        id: PlatformViewId,
        operation: PlatformViewFocusOperation,
        error: PlatformOperationError,
    },
}

impl PlatformViewHostEvent {
    #[must_use]
    pub const fn id(&self) -> PlatformViewId {
        match self {
            Self::Created(id) | Self::Focused(id) | Self::FocusFailed { id, .. } => *id,
            Self::CreationFailed(report) => report.id,
        }
    }
}

/// Commands the runtime sends to a host's platform view support, named
/// after Flutter's platform-view and text-input methods.
#[derive(Clone, Debug, PartialEq)]
pub enum PlatformViewCommand {
    /// Flutter `create`: make a native view of the registered `view_type`.
    Create {
        id: PlatformViewId,
        /// The view factory name the host registered.
        view_type: String,
        /// Encoded creation parameters, opaque to Incular.
        creation_params: Vec<u8>,
        /// Layout direction for the native view.
        layout_direction: TextDirection,
        /// Logical layout size and window-space origin at creation. None
        /// means the adapter explicitly begins creation without layout.
        initial_layout: Option<Rect>,
    },
    /// Flutter `resize` and `offset`, plus visibility: where the view is in
    /// the window, in logical pixels, after layout. `visible` is `false`
    /// while the view's widget is out of the tree or clipped away entirely.
    Place {
        id: PlatformViewId,
        /// The view's bounds in window coordinates.
        bounds: Rect,
        /// The part of `bounds` that ancestor clips leave visible.
        visible_bounds: Rect,
        /// Whether to show the view.
        visible: bool,
    },
    /// Flutter `touch`: a pointer event inside the view.
    Pointer {
        id: PlatformViewId,
        event: PlatformViewPointerEvent,
    },
    /// Flutter `rejectGesture`: discard the identified native contact.
    /// This is the nonzero Down packet embedder ID, not the framework
    /// pointer or the most recent sample ID.
    RejectGesture {
        id: PlatformViewId,
        embedder_id: u64,
    },
    /// Discard the current Darwin intercepted gesture when the framework
    /// Down has no separately addressable embedder ID.
    RejectCurrentDarwinGesture { id: PlatformViewId },
    /// Flutter `setDirection`.
    SetDirection {
        id: PlatformViewId,
        direction: TextDirection,
    },
    /// Flutter `TextInput.setPlatformViewClient`: the embedded view takes
    /// ownership of native text input, not a framework editing connection.
    SetTextInputClient { id: PlatformViewId },
    /// Flutter `clearFocus`: the native view gives up input focus.
    ClearFocus { id: PlatformViewId },
    /// Flutter `dispose`: the native view goes away.
    Dispose { id: PlatformViewId },
}

impl PlatformViewCommand {
    /// The view the command is for.
    #[must_use]
    pub fn id(&self) -> PlatformViewId {
        match self {
            Self::Create { id, .. }
            | Self::Place { id, .. }
            | Self::Pointer { id, .. }
            | Self::RejectGesture { id, .. }
            | Self::RejectCurrentDarwinGesture { id }
            | Self::SetDirection { id, .. }
            | Self::SetTextInputClient { id }
            | Self::ClearFocus { id }
            | Self::Dispose { id } => *id,
        }
    }

    /// The answer of a host on `system` that shows no native views
    /// ([`PlatformViewCompositing::Unsupported`]): each `Create` fails with
    /// an error for the app, and the commands after it need no answer.
    /// `system` is the name a reader knows, such as `"Linux"`.
    #[must_use]
    pub fn unsupported_on(&self, system: &str) -> Option<PlatformViewHostEvent> {
        let Self::Create { id, view_type, .. } = self else {
            return None;
        };
        let context = format!(
            "Incular shows no native views on {system}, so the view of type \"{view_type}\" \
             was not made"
        );
        Some(PlatformViewHostEvent::CreationFailed(
            PlatformViewCreationError {
                id: *id,
                error: PlatformOperationError::with_context(
                    PlatformOperationErrorKind::Unsupported,
                    context,
                ),
            },
        ))
    }
}

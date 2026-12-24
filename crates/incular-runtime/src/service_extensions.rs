//! Flutter's service extensions: named diagnostic requests with string
//! parameters and JSON replies, for tools that attach to a running app.
//!
//! The names, parameters, replies and state-changed events are Flutter's, so
//! a tool written against `ext.flutter.*` needs no other vocabulary. The
//! built-in extensions are matched by name when they are called, so an
//! application pays nothing for them until a tool calls one. `enabled`
//! answers them; a plain release build compiles `disabled` in its place,
//! which registers nothing and keeps no state.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use serde_json::{Map, Value};

use crate::Application;

/// What Flutter puts before every extension name on the wire.
pub const SERVICE_EXTENSION_PREFIX: &str = "ext.flutter.";

/// The event a changed extension value is announced with.
pub const SERVICE_EXTENSION_STATE_CHANGED: &str = "Flutter.ServiceExtensionStateChanged";

/// Whether this build registers service extensions. Flutter registers none
/// in a release build; a release build with the `devtools` feature does.
pub const SERVICE_EXTENSIONS_ENABLED: bool = cfg!(any(debug_assertions, feature = "devtools"));

/// The string parameters of one call.
pub type ServiceExtensionParameters = HashMap<String, String>;

/// The JSON object a call replies with.
pub type ServiceExtensionResult = Result<Map<String, Value>, ServiceExtensionError>;

/// A service extension call that could not be answered.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ServiceExtensionError {
    #[error("no service extension named `{0}` is registered")]
    NotRegistered(String),
    #[error("a service extension named `{0}` is already registered")]
    AlreadyRegistered(String),
    #[error("the `{0}` parameter is required")]
    MissingParameter(&'static str),
    #[error("the `{parameter}` parameter cannot be `{value}`")]
    InvalidParameter {
        parameter: &'static str,
        value: String,
    },
    #[error("{0}")]
    Failed(String),
}

macro_rules! service_extensions {
    ($($(#[$doc:meta])* $name:ident { $($variant:ident => $text:literal,)* })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant,)* }

        impl $name {
            /// Every extension of this group.
            pub const VALUES: &'static [Self] = &[$(Self::$variant,)*];

            /// The registered name, without [`SERVICE_EXTENSION_PREFIX`](crate::SERVICE_EXTENSION_PREFIX).
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $text,)* }
            }

            /// The extension with exactly this name.
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($text => Some(Self::$variant),)* _ => None }
            }
        }
    )*};
}

#[cfg(feature = "devtools")]
pub(crate) use service_extensions;

service_extensions! {
    /// Extensions of the application as a whole.
    FoundationServiceExtensions {
        Reassemble => "reassemble",
        Exit => "exit",
        ConnectedVmServiceUri => "connectedVmServiceUri",
        ActiveDevToolsServerAddress => "activeDevToolsServerAddress",
        PlatformOverride => "platformOverride",
        BrightnessOverride => "brightnessOverride",
    }
    /// Extensions of the frame scheduler.
    SchedulerServiceExtensions {
        TimeDilation => "timeDilation",
    }
    /// Extensions of platform channels and assets.
    ServicesServiceExtensions {
        ProfilePlatformChannels => "profilePlatformChannels",
        Evict => "evict",
    }
    /// Extensions of layout, paint and compositing.
    RenderingServiceExtensions {
        InvertOversizedImages => "invertOversizedImages",
        DebugPaint => "debugPaint",
        DebugPaintBaselinesEnabled => "debugPaintBaselinesEnabled",
        RepaintRainbow => "repaintRainbow",
        DebugDumpLayerTree => "debugDumpLayerTree",
        DebugDisableClipLayers => "debugDisableClipLayers",
        DebugDisablePhysicalShapeLayers => "debugDisablePhysicalShapeLayers",
        DebugDisableOpacityLayers => "debugDisableOpacityLayers",
        DebugDumpRenderTree => "debugDumpRenderTree",
        DebugDumpSemanticsTreeInTraversalOrder => "debugDumpSemanticsTreeInTraversalOrder",
        DebugDumpSemanticsTreeInInverseHitTestOrder => "debugDumpSemanticsTreeInInverseHitTestOrder",
        ProfileRenderObjectPaints => "profileRenderObjectPaints",
        ProfileRenderObjectLayouts => "profileRenderObjectLayouts",
    }
    /// Extensions of the widget tree.
    WidgetsServiceExtensions {
        DebugDumpApp => "debugDumpApp",
        DebugDumpFocusTree => "debugDumpFocusTree",
        ShowPerformanceOverlay => "showPerformanceOverlay",
        DidSendFirstFrameEvent => "didSendFirstFrameEvent",
        DidSendFirstFrameRasterizedEvent => "didSendFirstFrameRasterizedEvent",
        ProfileWidgetBuilds => "profileWidgetBuilds",
        ProfileUserWidgetBuilds => "profileUserWidgetBuilds",
        DebugAllowBanner => "debugAllowBanner",
        AccessibilityEvaluations => "accessibilityEvaluations",
    }
    /// Extensions of the accessibility inspector.
    AccessibilityServiceExtensions {
        GetSemanticsTree => "accessibility.getSemanticsTree",
        GetIssuesAndSemanticsTree => "accessibility.getIssuesAndSemanticsTree",
        EnableSemantics => "accessibility.enableSemantics",
        DisposeSemantics => "accessibility.disposeSemantics",
    }
}

/// The reply to one call. Most calls are answered before the caller gets it;
/// one that has to rebuild the application completes with the frame that
/// shows the result.
#[derive(Clone, Debug, Default)]
pub struct ServiceExtensionReply(Rc<RefCell<Option<ServiceExtensionResult>>>);

impl ServiceExtensionReply {
    fn ready(result: ServiceExtensionResult) -> Self {
        Self(Rc::new(RefCell::new(Some(result))))
    }

    /// Whether the reply has arrived.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.0.borrow().is_some()
    }

    /// The reply, once it has arrived.
    #[must_use]
    pub fn result(&self) -> Option<ServiceExtensionResult> {
        self.0.borrow().clone()
    }
}

/// An event for attached tools, Flutter's `BindingBase.postEvent`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceEvent {
    /// The event's name, such as `Flutter.ServiceExtensionStateChanged`.
    pub kind: String,
    pub stream: ServiceEventStream,
    pub data: Map<String, Value>,
}

/// Who an event is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServiceEventStream {
    /// Tools that show the state of the application.
    #[default]
    Extension,
    /// Tools that act on it, such as an editor that opens a source file.
    ToolEvent,
}

type EventListener = dyn Fn(&ServiceEvent);

/// Stops delivering service events when dropped.
#[must_use = "retain the subscription to receive service events"]
pub struct ServiceEventSubscription {
    _listener: Rc<EventListener>,
}

#[cfg(any(debug_assertions, feature = "devtools"))]
mod enabled;
#[cfg(any(debug_assertions, feature = "devtools"))]
pub(crate) use enabled::ServiceExtensions;
#[cfg(feature = "devtools")]
pub(crate) use enabled::no_window;
#[cfg(not(any(debug_assertions, feature = "devtools")))]
mod disabled;

impl Application {
    /// Flutter's `debugDumpApp`: the build mode and every mounted element.
    #[must_use]
    pub fn debug_dump_app(&self) -> String {
        let mode = if cfg!(debug_assertions) {
            "DEBUG MODE"
        } else {
            "RELEASE MODE"
        };
        let registry = self.registry.borrow();
        let trees: Vec<_> = registry
            .ids()
            .into_iter()
            .filter_map(|id| registry.get(id))
            .map(|record| record.runtime.tree().debug_describe_element_tree())
            .filter(|tree| !tree.is_empty())
            .collect();
        if trees.is_empty() {
            format!("Application - {mode}\n<no tree currently mounted>\n")
        } else {
            format!("Application - {mode}\n{}\n", trees.join("\n"))
        }
    }
}

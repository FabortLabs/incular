//! Flutter's service extensions: named diagnostic requests with string
//! parameters and JSON replies, for tools that attach to a running app.
//!
//! The names, parameters, replies and state-changed events are Flutter's, so
//! a tool written against `ext.flutter.*` needs no other vocabulary. The
//! built-in extensions are matched by name when they are called; an
//! application pays nothing for them until a tool calls one, and a release
//! build registers none.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::{Rc, Weak},
};

use incular_config::{Brightness, TargetPlatform};
use incular_platform::{PlatformChannelProfiler, WindowId};
use incular_semantics::DebugSemanticsDumpOrder;
use incular_widgets::{WidgetsApp, internal::DebugViewDescription};
use serde_json::{Map, Value, json};

use crate::{Application, FlutterAccessibilityInspector, Runtime};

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

            /// The registered name, without [`SERVICE_EXTENSION_PREFIX`].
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

impl FoundationServiceExtensions {
    const fn available(self) -> bool {
        !(matches!(self, Self::Exit) && cfg!(target_arch = "wasm32"))
    }
}

impl WidgetsServiceExtensions {
    const fn available(self) -> bool {
        !(matches!(self, Self::ShowPerformanceOverlay) && cfg!(target_arch = "wasm32"))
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

/// The listeners, shared with hooks that outlive one call.
#[derive(Clone, Default)]
pub(crate) struct ServiceEvents(Rc<RefCell<Vec<Weak<EventListener>>>>);

impl ServiceEvents {
    fn add(&self, listener: &Rc<EventListener>) {
        let mut listeners = self.0.borrow_mut();
        listeners.retain(|listener| listener.strong_count() != 0);
        listeners.push(Rc::downgrade(listener));
    }

    pub(crate) fn post(&self, kind: impl Into<String>, data: Map<String, Value>) {
        self.send(&ServiceEvent {
            kind: kind.into(),
            stream: ServiceEventStream::Extension,
            data,
        });
    }

    fn send(&self, event: &ServiceEvent) {
        // A listener may add or drop subscriptions.
        let listeners: Vec<_> = self.0.borrow().iter().filter_map(Weak::upgrade).collect();
        for listener in listeners {
            listener(event);
        }
    }
}

type Callback =
    Rc<RefCell<dyn FnMut(&mut Application, &ServiceExtensionParameters) -> ServiceExtensionResult>>;

/// A rebuild some caller waits for.
struct PendingFrames {
    windows: Vec<WindowId>,
    reply: ServiceExtensionReply,
    result: Map<String, Value>,
}

bitflags::bitflags! {
    /// The per-view switches Flutter keeps in globals. A window that opens
    /// while one is on starts with it on.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct ViewSwitches: u16 {
        const PAINT_SIZE = 1 << 0;
        const PAINT_BASELINES = 1 << 1;
        const DISABLE_CLIPS = 1 << 2;
        const DISABLE_PHYSICAL_SHAPES = 1 << 3;
        const DISABLE_OPACITY = 1 << 4;
        const INVERT_OVERSIZED_IMAGES = 1 << 5;
        const PROFILE_LAYOUTS = 1 << 6;
        const PROFILE_PAINTS = 1 << 7;
        const PROFILE_BUILDS = 1 << 8;
        const PROFILE_USER_BUILDS = 1 << 9;
    }
}

impl ViewSwitches {
    fn is_on(self, runtime: &Runtime) -> bool {
        let tree = runtime.tree();
        match self {
            Self::PAINT_SIZE => runtime.debug_paint_size_enabled(),
            Self::PAINT_BASELINES => runtime.debug_paint_baselines_enabled(),
            Self::DISABLE_CLIPS => runtime.debug_disable_clip_layers(),
            Self::DISABLE_PHYSICAL_SHAPES => runtime.debug_disable_physical_shape_layers(),
            Self::DISABLE_OPACITY => runtime.debug_disable_opacity_layers(),
            Self::INVERT_OVERSIZED_IMAGES => tree.debug_invert_oversized_images_enabled(),
            Self::PROFILE_LAYOUTS => tree.debug_profile_layouts_enabled(),
            Self::PROFILE_PAINTS => tree.debug_profile_paints_enabled(),
            Self::PROFILE_BUILDS => tree.debug_profile_builds_enabled(),
            Self::PROFILE_USER_BUILDS => tree.debug_profile_user_builds_enabled(),
            _ => false,
        }
    }

    fn turn(self, runtime: &mut Runtime, on: bool) {
        if self.is_on(runtime) == on {
            return;
        }
        match self {
            Self::PAINT_SIZE => runtime.set_debug_paint_size(on),
            Self::PAINT_BASELINES => runtime.set_debug_paint_baselines(on),
            Self::DISABLE_CLIPS => runtime.set_debug_disable_clip_layers(on),
            Self::DISABLE_PHYSICAL_SHAPES => runtime.set_debug_disable_physical_shape_layers(on),
            Self::DISABLE_OPACITY => runtime.set_debug_disable_opacity_layers(on),
            Self::INVERT_OVERSIZED_IMAGES => {
                runtime.set_debug_invert_oversized_images(on.then(Default::default));
            }
            Self::PROFILE_LAYOUTS => runtime.set_debug_profile_layouts(on),
            Self::PROFILE_PAINTS => runtime.tree_mut().set_debug_profile_paints(on),
            Self::PROFILE_BUILDS => runtime.tree_mut().set_debug_profile_builds(on),
            Self::PROFILE_USER_BUILDS => runtime.tree_mut().set_debug_profile_user_builds(on),
            _ => {}
        }
    }
}

/// What an application remembers once a tool has called an extension.
#[derive(Default)]
pub(crate) struct ServiceExtensions {
    custom: BTreeMap<String, Callback>,
    events: ServiceEvents,
    pending: Vec<PendingFrames>,
    switches: ViewSwitches,
    repaint_rainbow: bool,
    brightness: Option<Brightness>,
    /// What each host reported, to return to once the override ends.
    host_brightness: HashMap<WindowId, Brightness>,
    accessibility: Option<FlutterAccessibilityInspector>,
    #[cfg(feature = "devtools")]
    pub(crate) inspector: Option<Box<crate::widget_inspector_service::WidgetInspectorService>>,
}

fn flag(on: bool) -> Value {
    json!(if on { "true" } else { "false" })
}

fn object<const N: usize>(entries: [(&str, Value); N]) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn brightness_name(brightness: Brightness) -> &'static str {
    match brightness {
        Brightness::Light => "Brightness.light",
        Brightness::Dark => "Brightness.dark",
    }
}

impl Application {
    /// Registers an extension of the application or an embedder, callable as
    /// `ext.flutter.<name>`. A release build registers nothing.
    ///
    /// # Errors
    ///
    /// [`ServiceExtensionError::AlreadyRegistered`] when the name is taken,
    /// including by a built-in extension.
    pub fn register_service_extension(
        &mut self,
        name: impl Into<String>,
        callback: impl FnMut(&mut Self, &ServiceExtensionParameters) -> ServiceExtensionResult + 'static,
    ) -> Result<(), ServiceExtensionError> {
        let name = name.into();
        if !SERVICE_EXTENSIONS_ENABLED {
            return Ok(());
        }
        if self.has_service_extension(&name) {
            return Err(ServiceExtensionError::AlreadyRegistered(name));
        }
        self.extensions_mut()
            .custom
            .insert(name, Rc::new(RefCell::new(callback)));
        Ok(())
    }

    /// Registers an extension around one on/off value: it reads the value,
    /// or sets it when called with `enabled`, and announces each write.
    ///
    /// # Errors
    ///
    /// See [`Self::register_service_extension`].
    pub fn register_bool_service_extension(
        &mut self,
        name: impl Into<String>,
        getter: impl Fn(&mut Self) -> bool + 'static,
        setter: impl Fn(&mut Self, bool) + 'static,
    ) -> Result<(), ServiceExtensionError> {
        let name = name.into();
        self.register_service_extension(name.clone(), move |application, parameters| {
            if let Some(value) = parameters.get("enabled") {
                setter(application, value == "true");
                let value = getter(application);
                application.post_state_changed(&name, flag(value));
            }
            Ok(object([("enabled", flag(getter(application)))]))
        })
    }

    /// Registers an extension around one string: it reads the string, or
    /// sets it when called with `value`, and announces each write.
    ///
    /// # Errors
    ///
    /// See [`Self::register_service_extension`].
    pub fn register_string_service_extension(
        &mut self,
        name: impl Into<String>,
        getter: impl Fn(&mut Self) -> String + 'static,
        setter: impl Fn(&mut Self, &str) + 'static,
    ) -> Result<(), ServiceExtensionError> {
        let name = name.into();
        self.register_service_extension(name.clone(), move |application, parameters| {
            if let Some(value) = parameters.get("value") {
                setter(application, value);
                let value = getter(application);
                application.post_state_changed(&name, json!(value));
            }
            Ok(object([("value", json!(getter(application)))]))
        })
    }

    /// Whether [`Self::call_service_extension`] knows this name, with or
    /// without [`SERVICE_EXTENSION_PREFIX`].
    #[must_use]
    pub fn has_service_extension(&self, name: &str) -> bool {
        let name = name.strip_prefix(SERVICE_EXTENSION_PREFIX).unwrap_or(name);
        SERVICE_EXTENSIONS_ENABLED
            && (built_in(name).is_some()
                || self
                    .service_extensions
                    .as_ref()
                    .is_some_and(|extensions| extensions.custom.contains_key(name)))
    }

    /// Every extension of this build, without [`SERVICE_EXTENSION_PREFIX`].
    #[must_use]
    pub fn service_extension_names(&self) -> Vec<String> {
        if !SERVICE_EXTENSIONS_ENABLED {
            return Vec::new();
        }
        built_in_names()
            .chain(
                self.service_extensions
                    .iter()
                    .flat_map(|extensions| extensions.custom.keys().cloned()),
            )
            .collect()
    }

    /// Answers one request of an attached tool. The name may carry
    /// [`SERVICE_EXTENSION_PREFIX`].
    pub fn call_service_extension(
        &mut self,
        name: &str,
        parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionReply {
        let name = name.strip_prefix(SERVICE_EXTENSION_PREFIX).unwrap_or(name);
        if !SERVICE_EXTENSIONS_ENABLED {
            return ServiceExtensionReply::ready(Err(ServiceExtensionError::NotRegistered(
                name.to_owned(),
            )));
        }
        let custom = self
            .service_extensions
            .as_ref()
            .and_then(|extensions| extensions.custom.get(name).cloned());
        if let Some(callback) = custom {
            let result = match callback.try_borrow_mut() {
                Ok(mut callback) => callback(self, parameters),
                Err(_) => Err(ServiceExtensionError::Failed(format!(
                    "`{name}` called itself"
                ))),
            };
            return ServiceExtensionReply::ready(result);
        }
        match built_in(name) {
            Some(extension) => self.call_built_in(extension, parameters),
            None => ServiceExtensionReply::ready(Err(ServiceExtensionError::NotRegistered(
                name.to_owned(),
            ))),
        }
    }

    /// Delivers the events posted for attached tools, on the UI thread.
    pub fn on_service_event(
        &mut self,
        listener: impl Fn(&ServiceEvent) + 'static,
    ) -> ServiceEventSubscription {
        let listener: Rc<EventListener> = Rc::new(listener);
        self.extensions_mut().events.add(&listener);
        ServiceEventSubscription {
            _listener: listener,
        }
    }

    /// Sends an event to every attached tool. Without one it does nothing.
    pub fn post_service_event(&self, kind: impl Into<String>, data: Map<String, Value>) {
        if let Some(extensions) = &self.service_extensions {
            extensions.events.post(kind, data);
        }
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn post_tool_event(&self, kind: &str, data: Map<String, Value>) {
        if let Some(extensions) = &self.service_extensions {
            extensions.events.send(&ServiceEvent {
                kind: kind.to_owned(),
                stream: ServiceEventStream::ToolEvent,
                data,
            });
        }
    }

    /// Whether a tool asked for repaint colors. The host paints them.
    #[must_use]
    pub fn debug_repaint_rainbow_enabled(&self) -> bool {
        self.service_extensions
            .as_ref()
            .is_some_and(|extensions| extensions.repaint_rainbow)
    }

    pub(crate) fn extensions_mut(&mut self) -> &mut ServiceExtensions {
        self.service_extensions.get_or_insert_with(Box::default)
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn events(&self) -> ServiceEvents {
        self.service_extensions
            .as_ref()
            .map(|extensions| extensions.events.clone())
            .unwrap_or_default()
    }

    fn post_state_changed(&self, name: &str, value: Value) {
        self.post_service_event(
            SERVICE_EXTENSION_STATE_CHANGED,
            object([
                (
                    "extension",
                    json!(format!("{SERVICE_EXTENSION_PREFIX}{name}")),
                ),
                ("value", value),
            ]),
        );
    }

    fn call_built_in(
        &mut self,
        extension: BuiltIn,
        parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionReply {
        let result = match extension {
            BuiltIn::Foundation(extension) => match self.call_foundation(extension, parameters) {
                Ok(result) => result,
                Err(reply) => return reply,
            },
            BuiltIn::Scheduler(SchedulerServiceExtensions::TimeDilation) => {
                self.call_time_dilation(parameters)
            }
            BuiltIn::Services(extension) => Ok(self.call_services(extension, parameters)),
            BuiltIn::Rendering(extension) => Ok(self.call_rendering(extension, parameters)),
            BuiltIn::Widgets(extension) => self.call_widgets(extension, parameters),
            BuiltIn::Accessibility(extension) => self.call_accessibility(extension),
            #[cfg(feature = "devtools")]
            BuiltIn::Inspector(extension) => self.call_inspector(extension, parameters),
        };
        ServiceExtensionReply::ready(result)
    }

    fn call_foundation(
        &mut self,
        extension: FoundationServiceExtensions,
        parameters: &ServiceExtensionParameters,
    ) -> Result<ServiceExtensionResult, ServiceExtensionReply> {
        use FoundationServiceExtensions as E;
        let value = parameters.get("value");
        let reply = match extension {
            E::Reassemble => return Err(self.reassemble_and_reply(Map::new())),
            E::Exit => {
                self.shutdown();
                return Ok(Ok(Map::new()));
            }
            E::ConnectedVmServiceUri => {
                if let Some(value) = value {
                    incular_widgets::set_connected_service_uri(Some(value.clone()));
                }
                incular_widgets::connected_service_uri().unwrap_or_default()
            }
            E::ActiveDevToolsServerAddress => {
                if let Some(value) = value {
                    incular_widgets::set_active_dev_tools_server_address(Some(value.clone()));
                }
                incular_widgets::active_dev_tools_server_address().unwrap_or_default()
            }
            E::PlatformOverride => {
                if let Some(value) = value {
                    TargetPlatform::set_debug_default_override(TargetPlatform::from_name(value));
                    let platform = TargetPlatform::current();
                    self.for_each_runtime(|runtime| runtime.set_text_target_platform(platform));
                    self.post_state_changed(extension.name(), json!(platform.name()));
                    return Err(
                        self.reassemble_and_reply(object([("value", json!(platform.name()))]))
                    );
                }
                TargetPlatform::current().name().to_owned()
            }
            E::BrightnessOverride => {
                if let Some(value) = value {
                    self.override_brightness(match value.as_str() {
                        "Brightness.light" => Some(Brightness::Light),
                        "Brightness.dark" => Some(Brightness::Dark),
                        _ => None,
                    });
                    let name = brightness_name(self.diagnostic_brightness());
                    self.post_state_changed(extension.name(), json!(name));
                    return Err(self.reassemble_and_reply(object([("value", json!(name))])));
                }
                brightness_name(self.diagnostic_brightness()).to_owned()
            }
        };
        if value.is_some() {
            self.post_state_changed(extension.name(), json!(reply));
        }
        Ok(Ok(object([("value", json!(reply))])))
    }

    fn call_time_dilation(
        &mut self,
        parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionResult {
        const NAME: &str = SchedulerServiceExtensions::TimeDilation.name();
        // Dart prints a whole double with one decimal, as Debug does.
        let text = |value: f64| json!(format!("{value:?}"));
        if let Some(value) = parameters.get(NAME) {
            let invalid = || ServiceExtensionError::InvalidParameter {
                parameter: NAME,
                value: value.clone(),
            };
            let request = value.parse().map_err(|_| invalid())?;
            let dilation =
                incular_animation::debug_time_dilation(Some(request)).map_err(|_| invalid())?;
            self.post_state_changed(NAME, text(dilation));
        }
        Ok(object([(NAME, text(incular_animation::time_dilation()))]))
    }

    fn call_services(
        &mut self,
        extension: ServicesServiceExtensions,
        parameters: &ServiceExtensionParameters,
    ) -> Map<String, Value> {
        match extension {
            ServicesServiceExtensions::ProfilePlatformChannels => self.bool_extension(
                extension.name(),
                parameters,
                |_| PlatformChannelProfiler::shared().enabled(),
                |_, on| {
                    PlatformChannelProfiler::shared().set_enabled(on);
                },
            ),
            ServicesServiceExtensions::Evict => {
                if let Some(asset) = parameters.get("value") {
                    self.evict_asset(asset);
                    self.post_state_changed(extension.name(), json!(""));
                }
                object([("value", json!(""))])
            }
        }
    }

    fn call_rendering(
        &mut self,
        extension: RenderingServiceExtensions,
        parameters: &ServiceExtensionParameters,
    ) -> Map<String, Value> {
        use RenderingServiceExtensions as E;
        let switch = match extension {
            E::InvertOversizedImages => ViewSwitches::INVERT_OVERSIZED_IMAGES,
            E::DebugPaint => ViewSwitches::PAINT_SIZE,
            E::DebugPaintBaselinesEnabled => ViewSwitches::PAINT_BASELINES,
            E::DebugDisableClipLayers => ViewSwitches::DISABLE_CLIPS,
            E::DebugDisablePhysicalShapeLayers => ViewSwitches::DISABLE_PHYSICAL_SHAPES,
            E::DebugDisableOpacityLayers => ViewSwitches::DISABLE_OPACITY,
            E::ProfileRenderObjectPaints => ViewSwitches::PROFILE_PAINTS,
            E::ProfileRenderObjectLayouts => ViewSwitches::PROFILE_LAYOUTS,
            E::RepaintRainbow => {
                return self.bool_extension(
                    extension.name(),
                    parameters,
                    Self::debug_repaint_rainbow_enabled,
                    |application, on| {
                        let was_on = std::mem::replace(
                            &mut application.extensions_mut().repaint_rainbow,
                            on,
                        );
                        if was_on && !on {
                            // The colors of the last repaints have to go.
                            application.for_each_runtime(|runtime| runtime.frame_requested = true);
                        }
                    },
                );
            }
            E::DebugDumpLayerTree => {
                return self.dump_views("No render tree root was added to the binding.", |view| {
                    view.0.debug_describe_layer_tree(view.1)
                });
            }
            E::DebugDumpRenderTree => {
                return self.dump_views("No render tree root was added to the binding.", |view| {
                    view.0.debug_describe_render_tree(view.1)
                });
            }
            E::DebugDumpSemanticsTreeInTraversalOrder => {
                let order = DebugSemanticsDumpOrder::Traversal;
                return object([("data", json!(self.debug_dump_semantics_in_order(order)))]);
            }
            E::DebugDumpSemanticsTreeInInverseHitTestOrder => {
                let order = DebugSemanticsDumpOrder::InverseHitTest;
                return object([("data", json!(self.debug_dump_semantics_in_order(order)))]);
            }
        };
        self.switch_extension(extension.name(), parameters, switch)
    }

    fn call_widgets(
        &mut self,
        extension: WidgetsServiceExtensions,
        parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionResult {
        use WidgetsServiceExtensions as E;
        Ok(match extension {
            E::DebugDumpApp => object([("data", json!(self.debug_dump_app()))]),
            E::DebugDumpFocusTree => {
                let primary = self.primary_window();
                let dump = self
                    .registry
                    .borrow()
                    .get(primary)
                    .map(|record| record.runtime.debug_describe_focus_tree())
                    .unwrap_or_default();
                object([("data", json!(dump))])
            }
            E::ShowPerformanceOverlay => self.bool_extension(
                extension.name(),
                parameters,
                |_| WidgetsApp::show_performance_overlay_override(),
                |_, on| {
                    WidgetsApp::update_show_performance_overlay_override(on);
                },
            ),
            E::DebugAllowBanner => self.bool_extension(
                extension.name(),
                parameters,
                |_| WidgetsApp::debug_allow_banner_override(),
                |_, on| {
                    WidgetsApp::update_debug_allow_banner_override(on);
                },
            ),
            E::DidSendFirstFrameEvent => {
                object([("enabled", flag(self.scheduler_counters.frames_started > 0))])
            }
            E::DidSendFirstFrameRasterizedEvent => object([(
                "enabled",
                flag(self.scheduler_counters.frames_presented > 0),
            )]),
            E::ProfileWidgetBuilds => {
                self.switch_extension(extension.name(), parameters, ViewSwitches::PROFILE_BUILDS)
            }
            E::ProfileUserWidgetBuilds => self.switch_extension(
                extension.name(),
                parameters,
                ViewSwitches::PROFILE_USER_BUILDS,
            ),
            E::AccessibilityEvaluations => {
                let primary = self.primary_window();
                let evaluated = self.with_window_mut(primary, |record| {
                    record
                        .runtime
                        .flutter_accessibility_evaluations(parameters, None)
                });
                let result = evaluated
                    .ok_or_else(no_window)?
                    .map_err(|error| ServiceExtensionError::Failed(error.to_string()))?;
                match serde_json::to_value(result) {
                    Ok(Value::Object(result)) => result,
                    _ => return Err(ServiceExtensionError::Failed("not an object".into())),
                }
            }
        })
    }

    fn call_accessibility(
        &mut self,
        extension: AccessibilityServiceExtensions,
    ) -> ServiceExtensionResult {
        use AccessibilityServiceExtensions as E;
        let mut inspector = self
            .extensions_mut()
            .accessibility
            .take()
            .unwrap_or_default();
        let primary = self.primary_window();
        let reply = self.with_window_mut(primary, |record| {
            let runtime = &mut record.runtime;
            match extension {
                E::GetSemanticsTree => inspector.get_semantics_tree(runtime),
                E::GetIssuesAndSemanticsTree => inspector.get_issues_and_semantics_tree(runtime),
                E::EnableSemantics => inspector.enable_semantics(runtime),
                E::DisposeSemantics => inspector.dispose_semantics(),
            }
        });
        self.extensions_mut().accessibility = Some(inspector);
        reply.ok_or_else(no_window)
    }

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

    fn dump_views(
        &self,
        empty: &str,
        describe: impl Fn((&incular_widgets::internal::WidgetTree, DebugViewDescription)) -> String,
    ) -> Map<String, Value> {
        let registry = self.registry.borrow();
        let views: Vec<_> = registry
            .ids()
            .into_iter()
            .filter_map(|id| registry.get(id))
            .map(|record| {
                describe((
                    record.runtime.tree(),
                    DebugViewDescription {
                        physical_width: record.metrics.physical_size.width,
                        physical_height: record.metrics.physical_size.height,
                        device_pixel_ratio: record.metrics.scale_factor,
                    },
                ))
            })
            .collect();
        let data = if views.is_empty() {
            empty.to_owned()
        } else {
            views.join("\n\n")
        };
        object([("data", json!(data))])
    }

    pub(crate) fn bool_extension(
        &mut self,
        name: &str,
        parameters: &ServiceExtensionParameters,
        getter: impl Fn(&Self) -> bool,
        setter: impl FnOnce(&mut Self, bool),
    ) -> Map<String, Value> {
        if let Some(value) = parameters.get("enabled") {
            setter(self, value == "true");
            let value = getter(self);
            // The inspector's events carry the value itself, not its text.
            let value = if name.starts_with("inspector.") {
                json!(value)
            } else {
                flag(value)
            };
            self.post_state_changed(name, value);
        }
        object([("enabled", flag(getter(self)))])
    }

    fn switch_extension(
        &mut self,
        name: &str,
        parameters: &ServiceExtensionParameters,
        switch: ViewSwitches,
    ) -> Map<String, Value> {
        self.bool_extension(
            name,
            parameters,
            |application| {
                let registry = application.registry.borrow();
                let mut views = registry
                    .ids()
                    .into_iter()
                    .filter_map(|id| registry.get(id))
                    .peekable();
                if views.peek().is_none() {
                    return application
                        .service_extensions
                        .as_ref()
                        .is_some_and(|extensions| extensions.switches.contains(switch));
                }
                views.all(|record| switch.is_on(&record.runtime))
            },
            |application, on| {
                application.extensions_mut().switches.set(switch, on);
                application.for_each_runtime(|runtime| switch.turn(runtime, on));
            },
        )
    }

    fn for_each_runtime(&mut self, mut update: impl FnMut(&mut Runtime)) {
        for window in self.active_window_ids() {
            let _ = self.with_window_mut(window, |record| update(&mut record.runtime));
        }
    }

    /// Rebuilds every window and answers with `result` once each has drawn.
    fn reassemble_and_reply(&mut self, result: Map<String, Value>) -> ServiceExtensionReply {
        self.reassemble();
        let windows = self.active_window_ids();
        if windows.is_empty() {
            return ServiceExtensionReply::ready(Ok(result));
        }
        let reply = ServiceExtensionReply::default();
        self.extensions_mut().pending.push(PendingFrames {
            windows,
            reply: reply.clone(),
            result,
        });
        reply
    }

    /// Brings a window that opened after a switch was turned on up to date.
    pub(crate) fn apply_service_extension_switches(&mut self, window: WindowId) {
        let Some(extensions) = &self.service_extensions else {
            return;
        };
        let switches = extensions.switches;
        if !switches.is_empty() {
            let _ = self.with_window_mut(window, |record| {
                for switch in switches.iter() {
                    switch.turn(&mut record.runtime, true);
                }
            });
        }
    }

    /// Completes the calls that waited for this window's frame.
    pub(crate) fn note_service_extension_frame(&mut self, window: WindowId) {
        if self
            .service_extensions
            .as_ref()
            .is_none_or(|extensions| extensions.pending.is_empty())
        {
            return;
        }
        let live = self.active_window_ids();
        self.extensions_mut().pending.retain_mut(|pending| {
            pending
                .windows
                .retain(|waiting| *waiting != window && live.contains(waiting));
            if !pending.windows.is_empty() {
                return true;
            }
            *pending.reply.0.borrow_mut() = Some(Ok(std::mem::take(&mut pending.result)));
            false
        });
    }

    fn diagnostic_brightness(&self) -> Brightness {
        let overridden = self
            .service_extensions
            .as_ref()
            .and_then(|extensions| extensions.brightness);
        overridden
            .or_else(|| {
                let registry = self.registry.borrow();
                registry
                    .get(self.primary_window)
                    .map(|record| record.runtime.environment().brightness)
            })
            .unwrap_or_default()
    }

    fn override_brightness(&mut self, brightness: Option<Brightness>) {
        self.extensions_mut().brightness = brightness;
        for window in self.active_window_ids() {
            let environment = self
                .registry
                .borrow()
                .get(window)
                .map(|record| record.runtime.environment());
            if let Some(mut environment) = environment {
                if let Some(host) = self.extensions_mut().host_brightness.get(&window) {
                    environment.brightness = *host;
                }
                self.set_window_environment(window, environment);
            }
        }
        if brightness.is_none() {
            self.extensions_mut().host_brightness.clear();
        }
    }

    /// Keeps an overridden brightness while the host reports its own.
    pub(crate) fn overridden_brightness(
        &mut self,
        window: WindowId,
        host: Brightness,
    ) -> Brightness {
        let Some(extensions) = &mut self.service_extensions else {
            return host;
        };
        let Some(brightness) = extensions.brightness else {
            return host;
        };
        extensions.host_brightness.insert(window, host);
        brightness
    }
}

pub(crate) fn no_window() -> ServiceExtensionError {
    ServiceExtensionError::Failed("the application has no window".into())
}

#[derive(Clone, Copy)]
enum BuiltIn {
    Foundation(FoundationServiceExtensions),
    Scheduler(SchedulerServiceExtensions),
    Services(ServicesServiceExtensions),
    Rendering(RenderingServiceExtensions),
    Widgets(WidgetsServiceExtensions),
    Accessibility(AccessibilityServiceExtensions),
    #[cfg(feature = "devtools")]
    Inspector(crate::WidgetInspectorServiceExtensions),
}

fn built_in(name: &str) -> Option<BuiltIn> {
    #[cfg(feature = "devtools")]
    if let Some(name) = name.strip_prefix("inspector.") {
        return crate::WidgetInspectorServiceExtensions::from_name(name).map(BuiltIn::Inspector);
    }
    None.or_else(|| {
        FoundationServiceExtensions::from_name(name)
            .filter(|extension| extension.available())
            .map(BuiltIn::Foundation)
    })
    .or_else(|| SchedulerServiceExtensions::from_name(name).map(BuiltIn::Scheduler))
    .or_else(|| ServicesServiceExtensions::from_name(name).map(BuiltIn::Services))
    .or_else(|| RenderingServiceExtensions::from_name(name).map(BuiltIn::Rendering))
    .or_else(|| {
        WidgetsServiceExtensions::from_name(name)
            .filter(|extension| extension.available())
            .map(BuiltIn::Widgets)
    })
    .or_else(|| AccessibilityServiceExtensions::from_name(name).map(BuiltIn::Accessibility))
}

fn built_in_names() -> impl Iterator<Item = String> {
    let foundation = FoundationServiceExtensions::VALUES
        .iter()
        .filter(|extension| extension.available())
        .map(|extension| extension.name());
    let widgets = WidgetsServiceExtensions::VALUES
        .iter()
        .filter(|extension| extension.available())
        .map(|extension| extension.name());
    foundation
        .chain(SchedulerServiceExtensions::VALUES.iter().map(|e| e.name()))
        .chain(ServicesServiceExtensions::VALUES.iter().map(|e| e.name()))
        .chain(RenderingServiceExtensions::VALUES.iter().map(|e| e.name()))
        .chain(widgets)
        .chain(
            AccessibilityServiceExtensions::VALUES
                .iter()
                .map(|e| e.name()),
        )
        .map(str::to_owned)
        .chain(inspector_names())
}

#[cfg(feature = "devtools")]
fn inspector_names() -> impl Iterator<Item = String> {
    crate::WidgetInspectorServiceExtensions::VALUES
        .iter()
        .map(|extension| format!("inspector.{}", extension.name()))
}

#[cfg(not(feature = "devtools"))]
fn inspector_names() -> impl Iterator<Item = String> {
    std::iter::empty()
}

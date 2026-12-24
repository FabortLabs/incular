//! Flutter's `WidgetInspectorService`: the `ext.flutter.inspector.*`
//! extensions that a tool walks, selects and edits a live widget tree with.
//!
//! Replies are JSON in Flutter's shape. Objects are addressed by grouped
//! `inspector-N` tokens, which a tool releases a group at a time. Nothing is
//! collected before a tool asks, and no request builds or lays out a view.

use std::{collections::HashMap, panic::Location, rc::Rc, str::FromStr};

use incular_core::{
    ChangeNotifierSubscription, DiagnosticLevel, DiagnosticsNode, DiagnosticsSerializationOptions,
    FlutterStructuredErrorReporter, ValueNotifier,
};
use incular_devtools_protocol::{DebugValue, FlexParentFit};
use incular_platform::WindowId;
use incular_widgets::{
    FlutterInspectorObjectId, FlutterInspectorObjects, FlutterInspectorProjectRoots,
    internal::{ElementId, RenderObjectId, WidgetTree},
};
use serde_json::{Map, Value, json};

use crate::{
    Application, FlutterInspectorSelection, FlutterInspectorTarget, ServiceExtensionError,
    ServiceExtensionParameters, ServiceExtensionResult, service_extensions::no_window,
};

crate::service_extensions::service_extensions! {
    /// Extensions of the widget inspector, registered as `inspector.<name>`.
    WidgetInspectorServiceExtensions {
        StructuredErrors => "structuredErrors",
        Show => "show",
        WidgetLocationIdMap => "widgetLocationIdMap",
        DisposeAllGroups => "disposeAllGroups",
        DisposeGroup => "disposeGroup",
        IsWidgetTreeReady => "isWidgetTreeReady",
        DisposeId => "disposeId",
        SetPubRootDirectories => "setPubRootDirectories",
        AddPubRootDirectories => "addPubRootDirectories",
        RemovePubRootDirectories => "removePubRootDirectories",
        GetPubRootDirectories => "getPubRootDirectories",
        SetSelectionById => "setSelectionById",
        GetParentChain => "getParentChain",
        GetProperties => "getProperties",
        GetChildren => "getChildren",
        GetChildrenSummaryTree => "getChildrenSummaryTree",
        GetChildrenDetailsSubtree => "getChildrenDetailsSubtree",
        GetRootWidget => "getRootWidget",
        GetRootWidgetTree => "getRootWidgetTree",
        GetRootWidgetSummaryTree => "getRootWidgetSummaryTree",
        GetRootWidgetSummaryTreeWithPreviews => "getRootWidgetSummaryTreeWithPreviews",
        GetDetailsSubtree => "getDetailsSubtree",
        GetSelectedWidget => "getSelectedWidget",
        GetSelectedSummaryWidget => "getSelectedSummaryWidget",
        IsWidgetCreationTracked => "isWidgetCreationTracked",
        GetLayoutExplorerNode => "getLayoutExplorerNode",
        SetFlexFit => "setFlexFit",
        SetFlexFactor => "setFlexFactor",
        SetFlexProperties => "setFlexProperties",
    }
}

/// What an inspector token stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorObject {
    /// The view above a window's first widget, Flutter's `[root]` element.
    View(WindowId),
    Element(WindowId, ElementId),
    Render(WindowId, RenderObjectId),
    /// The value a serialized property described.
    PropertyValue(Value),
}

/// An inspector object that can be looked up again.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Target {
    View(WindowId),
    Element(WindowId, ElementId),
    Render(WindowId, RenderObjectId),
}

impl InspectorObject {
    const fn target(&self) -> Option<Target> {
        match *self {
            Self::View(window) => Some(Target::View(window)),
            Self::Element(window, element) => Some(Target::Element(window, element)),
            Self::Render(window, render) => Some(Target::Render(window, render)),
            Self::PropertyValue(_) => None,
        }
    }
}

impl From<Target> for InspectorObject {
    fn from(target: Target) -> Self {
        match target {
            Target::View(window) => Self::View(window),
            Target::Element(window, element) => Self::Element(window, element),
            Target::Render(window, render) => Self::Render(window, render),
        }
    }
}

type Site = &'static Location<'static>;

/// The state behind one application's `inspector.*` extensions.
pub struct WidgetInspectorService {
    objects: FlutterInspectorObjects<InspectorObject>,
    /// The registry holds objects weakly; these live as long as their token.
    issued: HashMap<FlutterInspectorObjectId, Rc<InspectorObject>>,
    by_target: HashMap<Target, Rc<InspectorObject>>,
    roots: FlutterInspectorProjectRoots,
    selection: Option<(WindowId, FlutterInspectorSelection)>,
    selection_changed: Option<Rc<dyn Fn()>>,
    selection_listener: Option<ChangeNotifierSubscription>,
    /// Every source location that a reply named; the index is its id.
    locations: Vec<(Site, String)>,
    location_ids: HashMap<Site, usize>,
    structured_errors: Option<StructuredErrors>,
    show: ValueNotifier<bool>,
}

impl Default for WidgetInspectorService {
    fn default() -> Self {
        Self {
            objects: FlutterInspectorObjects::default(),
            issued: HashMap::new(),
            by_target: HashMap::new(),
            roots: FlutterInspectorProjectRoots::default(),
            selection: None,
            selection_changed: None,
            selection_listener: None,
            locations: Vec::new(),
            location_ids: HashMap::new(),
            structured_errors: None,
            show: ValueNotifier::new(false),
        }
    }
}

impl Drop for WidgetInspectorService {
    fn drop(&mut self) {
        // The console gets later errors back.
        self.stop_structured_errors();
    }
}

struct StructuredErrors {
    reporter: Rc<FlutterStructuredErrorReporter>,
    previous: Option<Rc<dyn Fn(&incular_core::FlutterErrorDetails)>>,
}

/// How much of a subtree one reply describes, Flutter's
/// `InspectorSerializationDelegate`.
#[derive(Clone, Copy)]
struct Shape<'a> {
    group: &'a str,
    summary: bool,
    depth: usize,
    properties: bool,
    full_details: bool,
    previews: bool,
    layout: bool,
}

impl<'a> Shape<'a> {
    const fn node(group: &'a str) -> Self {
        Self {
            group,
            summary: false,
            depth: 0,
            properties: false,
            full_details: true,
            previews: false,
            layout: false,
        }
    }
}

/// One view's tree together with what names it.
#[derive(Clone, Copy)]
struct View<'a> {
    window: WindowId,
    tree: &'a WidgetTree,
}

impl View<'_> {
    /// Children in display order, looking through hidden scopes and, in a
    /// summary, through widgets other packages created.
    fn children(
        &self,
        target: Target,
        roots: Option<&FlutterInspectorProjectRoots>,
    ) -> Vec<Target> {
        let shown =
            |element| roots.is_none_or(|roots| self.tree.is_element_local_creation(element, roots));
        let element = match target {
            Target::Element(_, element) => element,
            Target::View(_) => {
                let Some(root) = self.tree.root() else {
                    return Vec::new();
                };
                if shown(root) {
                    return vec![Target::Element(self.window, root)];
                }
                root
            }
            Target::Render(..) => return Vec::new(),
        };
        self.tree
            .devtools_inspector_child_ids(element, shown)
            .unwrap_or_default()
            .into_iter()
            .map(|child| Target::Element(self.window, child))
            .collect()
    }

    fn parent(&self, target: Target) -> Option<Target> {
        match target {
            Target::Element(window, element) if self.tree.element_exists(element) => Some(
                self.tree
                    .parent(element)
                    .map_or(Target::View(window), |parent| {
                        Target::Element(window, parent)
                    }),
            ),
            _ => None,
        }
    }

    /// The element a render object's own diagnostics come from.
    fn element(&self, target: Target) -> Option<ElementId> {
        match target {
            Target::Element(_, element) => Some(element),
            Target::Render(_, render) => self.tree.element_for_render(render),
            Target::View(_) => None,
        }
    }
}

/// Prints a coordinate the way Dart's `double.toString` does.
fn dart_double(value: f32) -> String {
    if value.is_infinite() {
        if value > 0. { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        format!("{value:?}")
    }
}

fn required<'a>(
    parameters: &'a ServiceExtensionParameters,
    name: &'static str,
) -> Result<&'a str, ServiceExtensionError> {
    parameters
        .get(name)
        .map(String::as_str)
        .ok_or(ServiceExtensionError::MissingParameter(name))
}

fn group(parameters: &ServiceExtensionParameters) -> Result<&str, ServiceExtensionError> {
    parameters
        .get("groupName")
        .map_or_else(|| required(parameters, "objectGroup"), |name| Ok(name))
}

/// `arg0`, `arg1`, ... in order. Other keys, such as `isolateId`, are the
/// transport's own.
fn arguments(parameters: &ServiceExtensionParameters) -> Vec<&str> {
    (0..)
        .map_while(|index| parameters.get(&format!("arg{index}")))
        .map(String::as_str)
        .collect()
}

fn failed(error: impl ToString) -> ServiceExtensionError {
    ServiceExtensionError::Failed(error.to_string())
}

impl WidgetInspectorService {
    /// The project roots that decide what counts as the application's own.
    #[must_use]
    pub const fn project_roots(&self) -> &FlutterInspectorProjectRoots {
        &self.roots
    }

    /// Changes the project roots; later replies are classified against them.
    pub const fn project_roots_mut(&mut self) -> &mut FlutterInspectorProjectRoots {
        &mut self.roots
    }

    /// Whether a click selects a widget instead of reaching it, Flutter's
    /// `debugShowWidgetInspectorOverrideNotifier`. The host picks.
    #[must_use]
    pub const fn show_widget_inspector(&self) -> &ValueNotifier<bool> {
        &self.show
    }

    /// Runs after each change of the selection, Flutter's
    /// `selectionChangedCallback`.
    pub fn set_selection_changed_callback(&mut self, callback: Option<Rc<dyn Fn()>>) {
        self.selection_changed = callback;
        self.listen_to_selection();
    }

    /// The object a token stands for; a released token is an error.
    pub fn to_object(&self, id: &str) -> Result<Rc<InspectorObject>, ServiceExtensionError> {
        let id = FlutterInspectorObjectId::from_str(id).map_err(failed)?;
        self.objects
            .to_object(Some(id))
            .map_err(failed)?
            .ok_or_else(|| failed("Id does not exist."))
    }

    /// Issues or reuses the token of an object in one group.
    pub fn to_id(&mut self, object: InspectorObject, group: &str) -> String {
        let object = match object.target() {
            Some(target) => self
                .by_target
                .entry(target)
                .or_insert_with(|| Rc::new(object))
                .clone(),
            None => Rc::new(object),
        };
        let id = self
            .objects
            .to_id(Some(&object), group)
            .expect("a present object always gets a token");
        self.issued.entry(id).or_insert(object);
        id.to_string()
    }

    /// Releases every token of one group.
    pub fn dispose_group(&mut self, group: &str) {
        self.objects.dispose_group(group);
        self.drop_released();
    }

    /// Releases every token.
    pub fn dispose_all_groups(&mut self) {
        self.objects.dispose_all_groups();
        self.drop_released();
    }

    /// Releases one group's hold on a token.
    pub fn dispose_id(&mut self, id: &str, group: &str) -> Result<(), ServiceExtensionError> {
        let id = FlutterInspectorObjectId::from_str(id).map_err(failed)?;
        self.objects.dispose_id(Some(id), group).map_err(failed)?;
        self.drop_released();
        Ok(())
    }

    fn stop_structured_errors(&mut self) {
        if let Some(errors) = self.structured_errors.take() {
            incular_core::FlutterError::set_error_presenter(errors.previous);
        }
    }

    fn drop_released(&mut self) {
        let objects = &self.objects;
        self.issued
            .retain(|id, _| objects.to_object(Some(*id)).is_ok());
        self.by_target
            .retain(|_, object| Rc::strong_count(object) > 1);
    }

    fn listen_to_selection(&mut self) {
        self.selection_listener = self.selection.as_ref().and_then(|(_, selection)| {
            let callback = self.selection_changed.clone()?;
            Some(selection.add_listener(move || callback()))
        });
    }

    fn location_id(&mut self, site: Site, name: &str) -> usize {
        *self.location_ids.entry(site).or_insert_with(|| {
            self.locations.push((site, name.to_owned()));
            self.locations.len() - 1
        })
    }

    /// Flutter's `_locationIdMapToJson`: parallel lists for each file.
    fn location_map(&self) -> Map<String, Value> {
        let mut files: Map<String, Value> = Map::new();
        for (id, (site, name)) in self.locations.iter().enumerate() {
            let file = files
                .entry(site.file())
                .or_insert_with(|| json!({ "ids": [], "lines": [], "columns": [], "names": [] }));
            for (key, value) in [
                ("ids", json!(id)),
                ("lines", json!(site.line())),
                ("columns", json!(site.column())),
                ("names", json!(name)),
            ] {
                file[key]
                    .as_array_mut()
                    .expect("location lists are arrays")
                    .push(value);
            }
        }
        files
    }

    /// One node without its children.
    fn entry(&mut self, view: View<'_>, target: Target, shape: Shape<'_>) -> Map<String, Value> {
        let diagnostics = match target {
            Target::View(_) => Some(
                DiagnosticsNode::new("[root]", "_ElementDiagnosticableTreeNode")
                    .with_detail("widgetRuntimeType", "RootWidget")
                    .with_detail("stateful", false),
            ),
            Target::Element(..) | Target::Render(..) => view
                .element(target)
                .and_then(|element| view.tree.element_diagnostics_shallow(element)),
        };
        let Some(diagnostics) = diagnostics else {
            // Flutter describes an element that left the tree the same way.
            return Map::from_iter([
                ("description".into(), json!("DEFUNCT")),
                ("type".into(), json!("_ElementDiagnosticableTreeNode")),
            ]);
        };
        let mut json = if shape.full_details {
            diagnostics.to_json(DiagnosticsSerializationOptions::default(), &())
        } else {
            diagnostics.to_json_iterative(DiagnosticsSerializationOptions::default(), &())
        };
        if let Target::Render(..) = target
            && let Some(name) = render_name(&diagnostics)
        {
            json.insert("description".into(), json!(name));
        }
        if shape.full_details && !view.children(target, None).is_empty() {
            json.insert("hasChildren".into(), json!(true));
        }
        if shape.summary && shape.full_details {
            json.insert("summaryTree".into(), json!(true));
        }
        json.insert(
            "valueId".into(),
            json!(self.to_id(target.into(), shape.group)),
        );
        let mut local = false;
        if let Some(element) = view.element(target)
            && let Some(site) = view.tree.element_creation_site(element)
        {
            if shape.full_details {
                let name = json
                    .get("widgetRuntimeType")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                json.insert("locationId".into(), json!(self.location_id(site, &name)));
                json.insert(
                    "creationLocation".into(),
                    json!({
                        "file": site.file(),
                        "line": site.line(),
                        "column": site.column(),
                        "name": name,
                    }),
                );
            }
            local = view.tree.is_element_local_creation(element, &self.roots);
            if local {
                json.insert("createdByLocalProject".into(), json!(true));
            }
        }
        if shape.previews
            && let Some(text) = property_text(&diagnostics, "text")
        {
            json.insert("textPreview".into(), json!(text));
        }
        if shape.layout {
            self.describe_layout(view, target, &diagnostics, shape, &mut json);
        }
        if shape.properties {
            let level = if local {
                DiagnosticLevel::Fine
            } else {
                DiagnosticLevel::Info
            };
            json.insert(
                "properties".into(),
                self.properties(&diagnostics, Some(level), shape),
            );
        }
        json
    }

    fn properties(
        &mut self,
        node: &DiagnosticsNode,
        level: Option<DiagnosticLevel>,
        shape: Shape<'_>,
    ) -> Value {
        let options = DiagnosticsSerializationOptions {
            include_properties: shape.properties,
            subtree_depth: shape.depth.saturating_sub(1),
        };
        node.properties()
            .iter()
            .filter(|property| level.is_none_or(|level| !property.is_filtered(level)))
            .map(|property| {
                let mut json = property.to_json(options, &());
                let value = json
                    .get("value")
                    .or_else(|| json.get("description"))
                    .cloned()
                    .unwrap_or_default();
                let id = self.to_id(InspectorObject::PropertyValue(value), shape.group);
                json.insert("valueId".into(), json!(id));
                Value::Object(json)
            })
            .collect()
    }

    /// Adds the retained layout to a node, without laying anything out.
    fn describe_layout(
        &mut self,
        view: View<'_>,
        target: Target,
        diagnostics: &DiagnosticsNode,
        shape: Shape<'_>,
        json: &mut Map<String, Value>,
    ) {
        let constraints_json = |[min_width, max_width, min_height, max_height]: [f32; 4]| {
            let [min_width, max_width, min_height, max_height] =
                [min_width, max_width, min_height, max_height].map(dart_double);
            json!({
                "type": "BoxConstraints",
                "description": format!(
                    "BoxConstraints({min_width}<=w<={max_width}, {min_height}<=h<={max_height})"
                ),
                "minWidth": min_width,
                "minHeight": min_height,
                "maxWidth": max_width,
                "maxHeight": max_height,
            })
        };
        let size_json =
            |width, height| json!({ "width": dart_double(width), "height": dart_double(height) });
        let element = match target {
            Target::Element(_, element) => element,
            Target::Render(..) => return,
            Target::View(_) => {
                json.insert(
                    "renderObject".into(),
                    json!({ "description": view.tree.debug_render_view_name(), "type": "DiagnosticableTreeNode", "properties": [] }),
                );
                if let Some(size) = view.tree.root_layout_size() {
                    let (width, height) = (size.width, size.height);
                    json.insert(
                        "constraints".into(),
                        constraints_json([width, width, height, height]),
                    );
                    json.insert("size".into(), size_json(width, height));
                }
                return;
            }
        };
        let layout = view.tree.devtools_layout_inspection(element);
        // Flutter's flex slots have no render object of their own: what they
        // show is their child's.
        let slot = layout
            .as_ref()
            .filter(|layout| layout.parent_flex.is_some() && render_name(diagnostics).is_none())
            .and_then(|_| view.children(target, None).first().copied())
            .and_then(|child| match child {
                Target::Element(_, child) => view.tree.element_diagnostics_shallow(child),
                _ => None,
            });
        let diagnostics = slot.as_ref().unwrap_or(diagnostics);
        if let Some(name) = render_name(diagnostics) {
            let inner = Shape {
                properties: true,
                depth: 0,
                ..shape
            };
            let properties = self.properties(diagnostics, Some(DiagnosticLevel::Info), inner);
            json.insert(
                "renderObject".into(),
                json!({
                    "description": name,
                    "type": "DiagnosticableTreeNode",
                    "properties": properties,
                }),
            );
        }
        if shape.depth > 0
            && let Some(parent) = render_parent(view, element)
        {
            let inner = Shape {
                properties: true,
                depth: 0,
                layout: false,
                ..shape
            };
            let parent = self.entry(view, parent, inner);
            json.insert("parentRenderElement".into(), Value::Object(parent));
        }
        let Some(layout) = layout else {
            return;
        };
        if let Some(DebugValue::Constraints {
            min_width,
            max_width,
            min_height,
            max_height,
        }) = layout.incoming_constraints
        {
            json.insert(
                "constraints".into(),
                constraints_json([min_width, max_width, min_height, max_height]),
            );
        }
        json.insert("isBox".into(), json!(true));
        let [width, height] = layout.resolved_size;
        json.insert("size".into(), size_json(width, height));
        if let Some(flex) = layout.parent_flex {
            json.insert("flexFactor".into(), json!(flex.factor));
            let fit = match flex.fit {
                FlexParentFit::Tight => "tight",
                FlexParentFit::Loose => "loose",
            };
            json.insert("flexFit".into(), json!(fit));
        } else {
            let [x, y] = layout.local_offset;
            json.insert(
                "parentData".into(),
                json!({ "offsetX": dart_double(x), "offsetY": dart_double(y) }),
            );
        }
    }

    /// A node and its descendants. Work is kept on the heap: a deep tree
    /// must not overflow the thread that shows it.
    fn subtree(&mut self, view: View<'_>, root: Target, shape: Shape<'_>) -> Map<String, Value> {
        type Pending = (Option<usize>, Map<String, Value>, Option<Vec<Value>>);
        let mut stack = vec![(None, root, shape.depth)];
        let mut built: Vec<Pending> = Vec::new();
        while let Some((parent, target, depth)) = stack.pop() {
            let entry = self.entry(view, target, Shape { depth, ..shape });
            let index = built.len();
            let expanded = depth > 0;
            if expanded {
                let children = self.children(view, target, shape.summary);
                stack.extend(children.into_iter().rev().map(|child| {
                    // A details tree stays open until the next node that the
                    // summary tree shows as well.
                    let counts = shape.summary || depth > 1 || self.in_summary(view, child);
                    (Some(index), child, depth - usize::from(counts))
                }));
            }
            built.push((parent, entry, expanded.then(Vec::new)));
        }
        while let Some((parent, mut entry, children)) = built.pop() {
            if let Some(mut children) = children
                && (shape.full_details || !children.is_empty())
            {
                children.reverse();
                entry.insert("children".into(), Value::Array(children));
            }
            let Some(parent) = parent else {
                return entry;
            };
            built[parent]
                .2
                .as_mut()
                .expect("a parent with queued children keeps a list")
                .push(Value::Object(entry));
        }
        unreachable!("the root is always built")
    }

    fn children(&self, view: View<'_>, target: Target, summary: bool) -> Vec<Target> {
        view.children(target, summary.then_some(&self.roots))
    }

    fn in_summary(&self, view: View<'_>, target: Target) -> bool {
        match target {
            Target::Element(_, element) => {
                view.tree.is_element_local_creation(element, &self.roots)
            }
            _ => true,
        }
    }

    fn list(&mut self, view: View<'_>, targets: Vec<Target>, shape: Shape<'_>) -> Value {
        targets
            .into_iter()
            .map(|target| Value::Object(self.subtree(view, target, shape)))
            .collect()
    }

    fn parent_chain(&mut self, view: View<'_>, target: Target, group: &str) -> Value {
        let render = matches!(target, Target::Render(..));
        let mut chain = vec![target];
        let mut current = match target {
            // Render objects are named by the elements that own them.
            Target::Render(window, _) => view
                .element(target)
                .map(|element| Target::Element(window, element)),
            _ => Some(target),
        };
        while let Some(parent) = current.and_then(|current| view.parent(current)) {
            let link = match parent {
                Target::Element(window, element) if render => {
                    match view.tree.find_render_object(element) {
                        Ok(id) => Target::Render(window, id),
                        Err(_) => parent,
                    }
                }
                _ => parent,
            };
            if chain.last() != Some(&link) {
                chain.push(link);
            }
            current = Some(parent);
        }
        chain.reverse();
        let shape = Shape::node(group);
        chain
            .iter()
            .enumerate()
            .map(|(index, &link)| {
                let next = chain.get(index + 1).copied();
                let children = if render {
                    next.into_iter().collect()
                } else {
                    raw_children(view, link)
                };
                let child_index =
                    next.and_then(|next| children.iter().position(|child| *child == next));
                json!({
                    "node": self.subtree(view, link, shape),
                    "children": self.list(view, children, shape),
                    "childIndex": child_index,
                })
            })
            .collect()
    }
}

/// Direct children, including those an inspector scope hides: a parent chain
/// follows the actual tree.
fn raw_children(view: View<'_>, target: Target) -> Vec<Target> {
    match target {
        Target::View(window) => view
            .tree
            .root()
            .map(|root| Target::Element(window, root))
            .into_iter()
            .collect(),
        Target::Element(window, element) => view
            .tree
            .children(element)
            .unwrap_or_default()
            .iter()
            .map(|&child| Target::Element(window, child))
            .collect(),
        Target::Render(..) => Vec::new(),
    }
}

/// The nearest ancestor with a render object of its own.
fn render_parent(view: View<'_>, element: ElementId) -> Option<Target> {
    let own = view.tree.find_render_object(element).ok();
    let mut current = element;
    while let Some(parent) = view.tree.parent(current) {
        let render = view.tree.find_render_object(parent).ok();
        if render.is_some() && render != own {
            return Some(Target::Element(view.window, parent));
        }
        current = parent;
    }
    Some(Target::View(view.window))
}

fn property_text(node: &DiagnosticsNode, name: &str) -> Option<String> {
    let property = node
        .properties()
        .iter()
        .find(|property| property.name() == Some(name))?;
    let json = property.to_json(DiagnosticsSerializationOptions::default(), &());
    json.get("description")?.as_str().map(str::to_owned)
}

fn render_name(node: &DiagnosticsNode) -> Option<String> {
    property_text(node, "renderObject")
}

impl Application {
    /// The state behind the `inspector.*` service extensions.
    pub fn widget_inspector_service(&mut self) -> &mut WidgetInspectorService {
        self.extensions_mut()
            .inspector
            .get_or_insert_with(Box::default)
    }

    /// Reads one window's mounted tree.
    pub fn window_tree<R>(
        &self,
        window: WindowId,
        read: impl FnOnce(&WidgetTree) -> R,
    ) -> Option<R> {
        let registry = self.registry.borrow();
        registry
            .get(window)
            .map(|record| read(record.runtime.tree()))
    }

    /// Whether a click selects a widget instead of reaching it.
    #[must_use]
    pub fn debug_show_widget_inspector(&self) -> bool {
        self.service_extensions
            .as_ref()
            .and_then(|extensions| extensions.inspector.as_ref())
            .is_some_and(|inspector| inspector.show.value_untracked())
    }

    /// Turns the selection of widgets by click on or off. No widget is added
    /// or rebuilt for it; turning it off clears the selection.
    pub fn set_debug_show_widget_inspector(&mut self, show: bool) {
        let service = self.widget_inspector_service();
        service.show.set_value(show);
        if !show {
            self.clear_inspector_selection();
        }
    }

    /// Selects an element or render object for every attached tool, and
    /// announces where its widget was created. Returns whether the selection
    /// changed to another live object. An element that left the tree clears
    /// the selection; other objects leave it alone.
    pub fn set_inspector_selection(&mut self, object: &InspectorObject) -> bool {
        let Some(target) = object.target() else {
            return false;
        };
        let window = match target {
            Target::View(window) | Target::Element(window, _) | Target::Render(window, _) => window,
        };
        self.with_inspector_view(window, |service, runtime| {
            if service
                .selection
                .as_ref()
                .is_none_or(|(selected, _)| *selected != window)
            {
                service.selection = Some((window, FlutterInspectorSelection::new(runtime)));
                service.listen_to_selection();
            }
            let (_, selection) = service.selection.as_mut()?;
            let target = match target {
                Target::Element(_, element) if !runtime.tree().element_exists(element) => {
                    // An element that left the tree selects nothing.
                    let _ = selection.set_current_element(runtime, Some(element));
                    return None;
                }
                Target::Element(_, element) => {
                    FlutterInspectorTarget::for_element(runtime, element)
                }
                Target::Render(_, render) => FlutterInspectorTarget::for_render(runtime, render),
                Target::View(_) => None,
            }?;
            if !selection.set_selection(runtime, Some(target)).ok()? {
                return None;
            }
            let site = selection
                .current_element(runtime)
                .and_then(|element| runtime.tree().element_creation_site(element));
            Some(site)
        })
        .flatten()
        .map(|site| {
            if let Some(site) = site {
                let data = json!({
                    "fileUri": site.file(),
                    "line": site.line(),
                    "column": site.column(),
                    "source": "flutter.inspector",
                });
                let Value::Object(data) = data else {
                    unreachable!("a literal object")
                };
                self.post_tool_event("navigate", data);
            }
        })
        .is_some()
    }

    /// The selected element, while it is mounted.
    #[must_use]
    pub fn inspector_selection(&self) -> Option<(WindowId, ElementId)> {
        let service = self.service_extensions.as_ref()?.inspector.as_ref()?;
        let (window, selection) = service.selection.as_ref()?;
        let registry = self.registry.borrow();
        let element = selection.current_element(&registry.get(*window)?.runtime)?;
        Some((*window, element))
    }

    pub(crate) fn reset_structured_error_count(&self) {
        if let Some(errors) = self
            .service_extensions
            .as_ref()
            .and_then(|extensions| extensions.inspector.as_ref())
            .and_then(|inspector| inspector.structured_errors.as_ref())
        {
            errors.reporter.reset_error_count();
        }
    }

    fn with_inspector_view<R>(
        &mut self,
        window: WindowId,
        callback: impl FnOnce(&mut WidgetInspectorService, &crate::Runtime) -> R,
    ) -> Option<R> {
        self.widget_inspector_service();
        let registry = self.registry.borrow();
        let runtime = &registry.get(window)?.runtime;
        let service = self.service_extensions.as_mut()?.inspector.as_mut()?;
        Some(callback(service, runtime))
    }

    fn show_structured_errors(&mut self, on: bool) {
        if !on {
            self.widget_inspector_service().stop_structured_errors();
            return;
        }
        if self.widget_inspector_service().structured_errors.is_some() {
            return;
        }
        let reporter = Rc::new(FlutterStructuredErrorReporter::new());
        let events = self.events();
        let shared = reporter.clone();
        let previous = incular_core::FlutterError::set_error_presenter(Some(Rc::new(
            move |details: &incular_core::FlutterErrorDetails| {
                events.post("Flutter.Error", shared.event(details));
            },
        )));
        self.widget_inspector_service().structured_errors =
            Some(StructuredErrors { reporter, previous });
    }

    pub(crate) fn call_inspector(
        &mut self,
        extension: WidgetInspectorServiceExtensions,
        parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionResult {
        use WidgetInspectorServiceExtensions as E;
        let argument = || {
            parameters
                .get("arg")
                .or_else(|| parameters.get("id"))
                .filter(|id| !id.is_empty() && *id != "null")
                .map(String::as_str)
        };
        let result = match extension {
            E::StructuredErrors => {
                return Ok(self.bool_extension(
                    "inspector.structuredErrors",
                    parameters,
                    |application| {
                        application
                            .service_extensions
                            .as_ref()
                            .and_then(|extensions| extensions.inspector.as_ref())
                            .is_some_and(|inspector| inspector.structured_errors.is_some())
                    },
                    Self::show_structured_errors,
                ));
            }
            E::Show => {
                return Ok(self.bool_extension(
                    "inspector.show",
                    parameters,
                    Self::debug_show_widget_inspector,
                    Self::set_debug_show_widget_inspector,
                ));
            }
            E::WidgetLocationIdMap => Value::Object(self.widget_inspector_service().location_map()),
            E::DisposeAllGroups => {
                self.widget_inspector_service().dispose_all_groups();
                Value::Null
            }
            E::DisposeGroup => {
                self.widget_inspector_service()
                    .dispose_group(group(parameters)?);
                Value::Null
            }
            E::DisposeId => {
                if let Some(id) = argument() {
                    self.widget_inspector_service()
                        .dispose_id(id, group(parameters)?)?;
                }
                Value::Null
            }
            E::IsWidgetTreeReady => {
                let primary = self.primary_window();
                json!(
                    self.registry
                        .borrow()
                        .get(primary)
                        .is_some_and(|record| record.runtime.tree().root().is_some())
                )
            }
            E::SetPubRootDirectories | E::AddPubRootDirectories => {
                let roots = self.widget_inspector_service().project_roots_mut();
                roots.add(arguments(parameters));
                Value::Null
            }
            E::RemovePubRootDirectories => {
                let roots = self.widget_inspector_service().project_roots_mut();
                roots.remove(arguments(parameters));
                Value::Null
            }
            E::GetPubRootDirectories => {
                json!(
                    self.widget_inspector_service()
                        .project_roots()
                        .directories()
                )
            }
            E::SetSelectionById => match argument() {
                Some(id) => {
                    let object = self.widget_inspector_service().to_object(id)?;
                    json!(self.set_inspector_selection(&object))
                }
                None => json!(false),
            },
            // Release builds record no creation sites.
            E::IsWidgetCreationTracked => json!(cfg!(debug_assertions)),
            E::GetRootWidget
            | E::GetRootWidgetTree
            | E::GetRootWidgetSummaryTree
            | E::GetRootWidgetSummaryTreeWithPreviews => {
                let on = |name: &str| parameters.get(name).is_some_and(|value| value == "true");
                let shape = Shape::node(group(parameters)?);
                let whole = Shape {
                    depth: usize::MAX,
                    ..shape
                };
                let shape = match extension {
                    E::GetRootWidget => shape,
                    E::GetRootWidgetTree => Shape {
                        summary: on("isSummaryTree"),
                        previews: on("withPreviews"),
                        full_details: parameters
                            .get("fullDetails")
                            .is_none_or(|value| value != "false"),
                        ..whole
                    },
                    _ => Shape {
                        summary: true,
                        previews: extension == E::GetRootWidgetSummaryTreeWithPreviews,
                        ..whole
                    },
                };
                let window = self.primary_window();
                self.with_inspector_view(window, |service, runtime| {
                    let view = View {
                        window,
                        tree: runtime.tree(),
                    };
                    Value::Object(service.subtree(view, Target::View(window), shape))
                })
                .ok_or_else(no_window)?
            }
            E::GetSelectedWidget | E::GetSelectedSummaryWidget => {
                let group = group(parameters)?;
                let Some((window, _)) = self.inspector_selection() else {
                    return Ok(Map::from_iter([("result".into(), Value::Null)]));
                };
                self.with_inspector_view(window, |service, runtime| {
                    let (_, selection) = service.selection.as_ref()?;
                    let element = if extension == E::GetSelectedWidget {
                        selection.current_element(runtime)
                    } else {
                        selection.selected_summary_element(runtime, &service.roots)
                    }?;
                    let view = View {
                        window,
                        tree: runtime.tree(),
                    };
                    let target = Target::Element(window, element);
                    Some(Value::Object(service.subtree(
                        view,
                        target,
                        Shape::node(group),
                    )))
                })
                .flatten()
                .unwrap_or_default()
            }
            E::GetParentChain
            | E::GetProperties
            | E::GetChildren
            | E::GetChildrenSummaryTree
            | E::GetChildrenDetailsSubtree
            | E::GetDetailsSubtree
            | E::GetLayoutExplorerNode => {
                self.describe_object(extension, argument(), parameters)?
            }
            E::SetFlexFit | E::SetFlexFactor | E::SetFlexProperties => {
                json!(self.edit_flex(extension, argument(), parameters)?)
            }
        };
        Ok(Map::from_iter([("result".into(), result)]))
    }

    fn clear_inspector_selection(&mut self) {
        if let Some((_, selection)) = &mut self.widget_inspector_service().selection {
            selection.clear();
        }
    }

    /// Answers the requests about one addressed object.
    fn describe_object(
        &mut self,
        extension: WidgetInspectorServiceExtensions,
        id: Option<&str>,
        parameters: &ServiceExtensionParameters,
    ) -> Result<Value, ServiceExtensionError> {
        use WidgetInspectorServiceExtensions as E;
        let shape = Shape::node(group(parameters)?);
        let empty = match extension {
            E::GetDetailsSubtree => Value::Null,
            E::GetLayoutExplorerNode => json!({}),
            _ => json!([]),
        };
        let Some(id) = id else {
            return Ok(empty);
        };
        let object = self.widget_inspector_service().to_object(id)?;
        let Some(target) = object.target() else {
            return match extension {
                E::GetParentChain => Err(failed(
                    "Cannot get parent chain for node of type PropertyValue",
                )),
                _ => Ok(empty),
            };
        };
        let depth = |default| match parameters.get("subtreeDepth") {
            None => Ok(default),
            Some(value) => value
                .parse()
                .map_err(|_| ServiceExtensionError::InvalidParameter {
                    parameter: "subtreeDepth",
                    value: value.clone(),
                }),
        };
        let shape = match extension {
            E::GetChildrenSummaryTree => Shape {
                summary: true,
                ..shape
            },
            E::GetChildrenDetailsSubtree => Shape {
                properties: true,
                ..shape
            },
            E::GetDetailsSubtree => Shape {
                properties: true,
                depth: depth(2)?,
                ..shape
            },
            E::GetLayoutExplorerNode => Shape {
                summary: true,
                layout: true,
                depth: depth(1)?,
                ..shape
            },
            _ => shape,
        };
        let window = match target {
            Target::View(window) | Target::Element(window, _) | Target::Render(window, _) => window,
        };
        self.with_inspector_view(window, |service, runtime| {
            let view = View {
                window,
                tree: runtime.tree(),
            };
            match extension {
                E::GetParentChain => service.parent_chain(view, target, shape.group),
                E::GetProperties => view
                    .element(target)
                    .and_then(|element| view.tree.element_diagnostics_shallow(element))
                    .map_or_else(|| json!([]), |node| service.properties(&node, None, shape)),
                E::GetDetailsSubtree | E::GetLayoutExplorerNode => {
                    Value::Object(service.subtree(view, target, shape))
                }
                _ => {
                    let children = service.children(view, target, shape.summary);
                    service.list(view, children, shape)
                }
            }
        })
        .ok_or_else(no_window)
    }

    /// Changes a mounted flex slot or flex box in place, as the Layout
    /// Explorer does. Any other object is left alone.
    fn edit_flex(
        &mut self,
        extension: WidgetInspectorServiceExtensions,
        id: Option<&str>,
        parameters: &ServiceExtensionParameters,
    ) -> Result<bool, ServiceExtensionError> {
        use WidgetInspectorServiceExtensions as E;
        let choice = |name: &'static str, prefix: &str, choices: &[&str]| {
            let value = required(parameters, name)?;
            value
                .strip_prefix(prefix)
                .filter(|value| choices.contains(value))
                .map(|value| {
                    let mut value = value.to_owned();
                    value[..1].make_ascii_uppercase();
                    (name, DebugValue::Enum(value))
                })
                .ok_or_else(|| ServiceExtensionError::InvalidParameter {
                    parameter: name,
                    value: value.to_owned(),
                })
        };
        let edits = match extension {
            E::SetFlexFit => vec![choice("flexFit", "FlexFit.", &["tight", "loose"])?],
            E::SetFlexFactor => {
                let value = required(parameters, "flexFactor")?;
                // A slot without a factor takes its own size, as with 0.
                let factor = if value == "null" { "0" } else { value };
                let factor =
                    factor
                        .parse()
                        .map_err(|_| ServiceExtensionError::InvalidParameter {
                            parameter: "flexFactor",
                            value: value.to_owned(),
                        })?;
                vec![("flexFactor", DebugValue::Uint(factor))]
            }
            _ => vec![
                choice(
                    "mainAxisAlignment",
                    "MainAxisAlignment.",
                    &[
                        "start",
                        "end",
                        "center",
                        "spaceBetween",
                        "spaceAround",
                        "spaceEvenly",
                    ],
                )?,
                choice(
                    "crossAxisAlignment",
                    "CrossAxisAlignment.",
                    &["start", "end", "center", "stretch", "baseline"],
                )?,
            ],
        };
        let Some(id) = id else {
            return Ok(false);
        };
        let object = self.widget_inspector_service().to_object(id)?;
        let InspectorObject::Element(window, element) = *object else {
            return Ok(false);
        };
        let target = self
            .registry
            .borrow()
            .get(window)
            .and_then(|record| record.runtime.tree().devtools_id_for_element(element));
        Ok(target.is_some_and(|target| {
            edits
                .iter()
                .all(|(name, value)| self.devtools_edit_property(target, name, value))
        }))
    }
}

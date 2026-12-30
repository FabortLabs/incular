//! The `inspector.*` service extensions over a live widget tree.
#![cfg(all(debug_assertions, feature = "devtools"))]

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

use incular_config::{Constraints, CrossAxisAlignment, EdgeInsets, TextDirection};
use incular_core::{Color, FlutterError, FlutterErrorDetails, Size};
use incular_platform::WindowId;
use incular_runtime::{
    Application, InspectorObject, ServiceEventStream, ServiceExtensionError, ServiceExtensionResult,
};
use incular_widgets::{
    Center, ColoredBox, Column, Directionality, Flexible, Padding, Row, SizedBox, Stack, Text,
    Widget, internal::ElementId,
};
use serde_json::{Value, json};

fn invoke(app: &mut Application, name: &str, entries: &[(&str, &str)]) -> ServiceExtensionResult {
    let parameters: HashMap<_, _> = entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    app.call_service_extension(&format!("ext.flutter.inspector.{name}"), &parameters)
        .result()
        .expect("inspector extensions answer at once")
}

fn call(app: &mut Application, name: &str, entries: &[(&str, &str)]) -> Value {
    invoke(app, name, entries).unwrap()["result"].clone()
}

fn frame(app: &mut Application) {
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(800., 600.)),
        Instant::now(),
    )
    .unwrap();
}

fn mount(build: impl Fn() -> Widget + 'static) -> (Application, WindowId) {
    let mut app = Application::new(move |_| build()).unwrap();
    frame(&mut app);
    let window = app.primary_window();
    (app, window)
}

fn abc() -> Widget {
    let text = |name: &'static str| {
        Widget::from(Text::new(name))
            .with_key(name)
            .track_inspector_source()
    };
    let stack = Widget::from(Stack::new([text("a"), text("b"), text("c")])).with_key("stack");
    Directionality::new(TextDirection::Ltr, stack).into()
}

fn flex_row() -> Widget {
    let slot = Flexible::new(ColoredBox::new(
        Color::BLACK,
        SizedBox::from_size(Size::new(14., 14.)),
    ));
    let row = Row::new([
        Widget::from(slot).with_key("slot"),
        SizedBox::from_size(Size::new(14., 10.)).into(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Center);
    let row = Center::new(Widget::from(row).with_key("row"));
    Directionality::new(TextDirection::Ltr, row).into()
}

fn element(app: &Application, window: WindowId, key: &str) -> ElementId {
    app.window_tree(window, |tree| tree.element_with_key(&key.into()))
        .flatten()
        .unwrap()
}

fn id(app: &mut Application, window: WindowId, key: &str, group: &str) -> String {
    let element = element(app, window, key);
    app.widget_inspector_service()
        .to_id(InspectorObject::Element(window, element), group)
}

fn descriptions(node: &Value) -> Vec<String> {
    let mut found = vec![node["description"].as_str().unwrap().to_owned()];
    for child in node["children"].as_array().into_iter().flatten() {
        found.extend(descriptions(child));
    }
    found
}

#[test]
fn groups_keep_a_token_until_the_last_one_is_disposed() {
    let (mut app, window) = mount(abc);
    let a = id(&mut app, window, "a", "one");
    let b = id(&mut app, window, "b", "one");
    assert_ne!(a, b);
    assert_eq!(id(&mut app, window, "a", "two"), a);
    let extra = ("isolateId", "isolates/1");
    call(
        &mut app,
        "disposeId",
        &[("arg", &b), ("objectGroup", "one"), extra],
    );
    assert!(app.widget_inspector_service().to_object(&b).is_err());
    call(&mut app, "disposeGroup", &[("objectGroup", "one")]);
    let a_element = element(&app, window, "a");
    assert_eq!(
        *app.widget_inspector_service().to_object(&a).unwrap(),
        InspectorObject::Element(window, a_element)
    );
    call(&mut app, "disposeGroup", &[("objectGroup", "two")]);
    assert!(app.widget_inspector_service().to_object(&a).is_err());
    let fresh = id(&mut app, window, "a", "one");
    assert_ne!(fresh, a);
    call(&mut app, "disposeAllGroups", &[]);
    assert!(app.widget_inspector_service().to_object(&fresh).is_err());
}

#[test]
fn selection_notifies_tools_once_and_reports_its_source() {
    let (mut app, window) = mount(abc);
    let changes = Rc::new(Cell::new(0));
    app.widget_inspector_service()
        .set_selection_changed_callback(Some(Rc::new({
            let changes = changes.clone();
            move || changes.set(changes.get() + 1)
        })));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.on_service_event({
        let events = events.clone();
        move |event| events.borrow_mut().push(event.clone())
    });
    assert!(!app.set_inspector_selection(&InspectorObject::PropertyValue(json!("invalid"))));
    assert_eq!(changes.get(), 0);

    let a = id(&mut app, window, "a", "group");
    let select = [("arg", a.as_str()), ("objectGroup", "group")];
    assert_eq!(call(&mut app, "setSelectionById", &select), json!(true));
    assert_eq!(call(&mut app, "setSelectionById", &select), json!(false));
    assert_eq!(changes.get(), 1);
    assert_eq!(
        app.inspector_selection(),
        Some((window, element(&app, window, "a")))
    );
    let navigate = events.borrow_mut().pop().unwrap();
    assert_eq!(
        (navigate.kind.as_str(), navigate.stream),
        ("navigate", ServiceEventStream::ToolEvent)
    );
    assert_eq!(navigate.data["fileUri"], file!());
    assert_eq!(navigate.data["source"], "flutter.inspector");
    assert!(events.borrow().is_empty());

    let b = element(&app, window, "b");
    let render = app
        .window_tree(window, |tree| tree.find_render_object(b).unwrap())
        .unwrap();
    assert!(app.set_inspector_selection(&InspectorObject::Render(window, render)));
    assert_eq!(changes.get(), 2);
    assert_eq!(app.inspector_selection(), Some((window, b)));

    // Project roots decide what is the application's own, and only then.
    let selected =
        |app: &mut Application| call(app, "getSelectedWidget", &[("objectGroup", "group")]);
    let directory = source_directory();
    let node = selected(&mut app);
    assert_eq!(node["creationLocation"]["file"], file!());
    call(
        &mut app,
        "addPubRootDirectories",
        &[("arg0", "/unrelated"), ("isolateId", "1")],
    );
    assert!(selected(&mut app).get("createdByLocalProject").is_none());
    assert_eq!(
        call(
            &mut app,
            "getSelectedSummaryWidget",
            &[("objectGroup", "group")]
        ),
        Value::Null
    );
    call(&mut app, "addPubRootDirectories", &[("arg0", &directory)]);
    assert_eq!(selected(&mut app)["createdByLocalProject"], json!(true));
    call(
        &mut app,
        "removePubRootDirectories",
        &[("arg0", "/unrelated")],
    );
    assert_eq!(selected(&mut app)["createdByLocalProject"], json!(true));
    call(
        &mut app,
        "removePubRootDirectories",
        &[("arg0", &directory)],
    );
    assert!(selected(&mut app).get("createdByLocalProject").is_none());

    let locations = call(&mut app, "widgetLocationIdMap", &[]);
    let file = &locations[file!()];
    assert_eq!(
        file["ids"].as_array().unwrap().len(),
        file["lines"].as_array().unwrap().len()
    );
    assert_eq!(file["names"][0], "Text");
}

#[test]
fn chains_children_properties_and_trees_address_live_elements() {
    let (mut app, window) = mount(abc);
    let group = ("objectGroup", "group");
    let b = id(&mut app, window, "b", "group");
    let chain = call(&mut app, "getParentChain", &[("arg", &b), group]);
    let chain = chain.as_array().unwrap();
    assert_eq!(chain[0]["node"]["description"], "[root]");
    assert_eq!(chain.last().unwrap()["node"]["valueId"], json!(b));
    assert_eq!(chain.last().unwrap()["childIndex"], Value::Null);
    for link in chain.windows(2) {
        let index = usize::try_from(link[0]["childIndex"].as_u64().unwrap()).unwrap();
        assert_eq!(
            link[0]["children"][index]["valueId"],
            link[1]["node"]["valueId"]
        );
    }

    let stack = id(&mut app, window, "stack", "group");
    let children = call(&mut app, "getChildren", &[("arg", &stack), group]);
    assert_eq!(children.as_array().unwrap().len(), 3);
    assert_eq!(children[1]["valueId"], json!(b));
    let details = call(
        &mut app,
        "getChildrenDetailsSubtree",
        &[("arg", &stack), group],
    );
    assert_eq!(details[1]["valueId"], json!(b));
    let property = &details[1]["properties"][0];
    let value = app
        .widget_inspector_service()
        .to_object(property["valueId"].as_str().unwrap())
        .unwrap();
    assert!(matches!(&*value, InspectorObject::PropertyValue(_)));
    let properties = call(&mut app, "getProperties", &[("arg", &b), group]);
    assert!(
        properties.as_array().unwrap().len() >= details[1]["properties"].as_array().unwrap().len()
    );

    let subtree = call(&mut app, "getDetailsSubtree", &[("arg", &stack), group]);
    assert_eq!(subtree["valueId"], json!(stack));
    assert!(
        subtree["children"][0]["properties"][0]
            .get("children")
            .is_none()
    );
    let deep = [("arg", stack.as_str()), group, ("subtreeDepth", "3")];
    let deep = call(&mut app, "getDetailsSubtree", &deep);
    assert!(
        deep["children"][0]["properties"][0]
            .get("children")
            .is_some()
    );

    let root_group = ("groupName", "group");
    let full = call(&mut app, "getRootWidgetTree", &[root_group]);
    assert!(
        descriptions(&full)
            .iter()
            .any(|name| name.starts_with("Stack"))
    );
    assert!(full.get("summaryTree").is_none());
    let brief = [
        root_group,
        ("fullDetails", "false"),
        ("withPreviews", "true"),
    ];
    let brief = call(&mut app, "getRootWidgetTree", &brief);
    assert!(brief.get("type").is_none() && brief.get("valueId").is_some());
    assert!(brief.to_string().contains(r#""textPreview":"a""#));

    call(
        &mut app,
        "addPubRootDirectories",
        &[("arg0", "crates/incular-runtime")],
    );
    let directory = source_directory();
    call(&mut app, "addPubRootDirectories", &[("arg0", &directory)]);
    let summary = call(
        &mut app,
        "getRootWidgetSummaryTreeWithPreviews",
        &[root_group],
    );
    let names = descriptions(&summary);
    // Debug builds know the line of every widget the test wrote.
    assert_eq!(names.len(), 6, "{names:?}");
    let written_stack = &summary["children"][0]["children"][0];
    assert_eq!(written_stack["children"][2]["textPreview"], "c");
    assert_eq!(summary["summaryTree"], json!(true));
    let local = call(
        &mut app,
        "getChildrenSummaryTree",
        &[("arg", &stack), group],
    );
    assert_eq!(local.as_array().unwrap().len(), 3);
}

#[test]
fn layout_explorer_reads_and_edits_the_mounted_flex() {
    let (mut app, window) = mount(flex_row);
    let row = id(&mut app, window, "row", "group");
    let slot = id(&mut app, window, "slot", "group");
    let node = |app: &mut Application, id: &str| {
        let request = [("id", id), ("groupName", "group"), ("subtreeDepth", "1")];
        call(app, "getLayoutExplorerNode", &request)
    };
    let result = node(&mut app, &row);
    assert!(
        result["renderObject"]["description"]
            .as_str()
            .unwrap()
            .starts_with("RenderFlex")
    );
    assert!(
        result["parentRenderElement"]["description"]
            .as_str()
            .unwrap()
            .starts_with("Center")
    );
    let constraints = &result["constraints"];
    assert_eq!(constraints["type"], "BoxConstraints");
    assert_eq!(constraints["minWidth"], "0.0");
    assert_eq!(constraints["maxWidth"], "800.0");
    assert_eq!(constraints["maxHeight"], "600.0");
    assert_eq!(result["isBox"], json!(true));
    assert_eq!(
        result["size"],
        json!({ "width": "800.0", "height": "14.0" })
    );
    assert_eq!(
        result["parentData"],
        json!({ "offsetX": "0.0", "offsetY": "293.0" })
    );
    assert!(result.get("flexFactor").is_none());

    let result = node(&mut app, &slot);
    assert_eq!(
        (&result["flexFactor"], &result["flexFit"]),
        (&json!(1), &json!("loose"))
    );
    let render = result["renderObject"]["description"].as_str().unwrap();
    assert!(render.starts_with("_RenderColoredBox"), "{render}");
    assert_eq!(result["constraints"]["maxWidth"], "786.0");
    let fit = [("id", slot.as_str()), ("flexFit", "FlexFit.tight")];
    assert_eq!(call(&mut app, "setFlexFit", &fit), json!(true));
    let factor = [("id", slot.as_str()), ("flexFactor", "3")];
    assert_eq!(call(&mut app, "setFlexFactor", &factor), json!(true));
    frame(&mut app);
    let result = node(&mut app, &slot);
    assert_eq!(
        (&result["flexFactor"], &result["flexFit"]),
        (&json!(3), &json!("tight"))
    );

    let alignment = |app: &mut Application, kind: &str| {
        let result = node(app, &row);
        let properties = result["renderObject"]["properties"]
            .as_array()
            .unwrap()
            .clone();
        properties
            .iter()
            .find(|property| property["type"] == json!(format!("EnumProperty<{kind}>")))
            .unwrap()["description"]
            .clone()
    };
    assert_eq!(alignment(&mut app, "MainAxisAlignment"), "start");
    assert_eq!(alignment(&mut app, "CrossAxisAlignment"), "center");
    let edit = [
        ("id", row.as_str()),
        ("mainAxisAlignment", "MainAxisAlignment.center"),
        ("crossAxisAlignment", "CrossAxisAlignment.start"),
    ];
    assert_eq!(call(&mut app, "setFlexProperties", &edit), json!(true));
    frame(&mut app);
    assert_eq!(alignment(&mut app, "MainAxisAlignment"), "center");
    assert_eq!(alignment(&mut app, "CrossAxisAlignment"), "start");
    assert!(matches!(
        invoke(
            &mut app,
            "setFlexFit",
            &[("id", &slot), ("flexFit", "FlexFit.wide")]
        ),
        Err(ServiceExtensionError::InvalidParameter { .. })
    ));

    let root = app
        .widget_inspector_service()
        .to_id(InspectorObject::View(window), "group");
    let result = node(&mut app, &root);
    assert_eq!(result["description"], "[root]");
    assert!(
        result["renderObject"]["description"]
            .as_str()
            .unwrap()
            .contains("RenderView")
    );
    assert!(result.get("parentRenderElement").is_none() && result.get("isBox").is_none());
    assert_eq!(result["constraints"]["minWidth"], "800.0");
    assert_eq!(
        result["size"],
        json!({ "width": "800.0", "height": "600.0" })
    );
}

#[test]
fn show_and_structured_errors_switch_and_announce() {
    let (mut app, window) = mount(abc);
    let notified = Rc::new(Cell::new(0));
    let _notifier = app
        .widget_inspector_service()
        .show_widget_inspector()
        .add_listener({
            let notified = notified.clone();
            move || notified.set(notified.get() + 1)
        });
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.on_service_event({
        let events = events.clone();
        move |event| events.borrow_mut().push(event.clone())
    });
    let requested = app.frame_requested(window);
    for (value, notifications, announced) in [("true", 1, 1), ("true", 1, 2), ("false", 2, 3)] {
        let reply = invoke(&mut app, "show", &[("enabled", value)]).unwrap();
        assert_eq!(reply["enabled"], value);
        let event = events.borrow().last().unwrap().data.clone();
        assert_eq!(event["value"], json!(value == "true"));
        assert_eq!(invoke(&mut app, "show", &[]).unwrap()["enabled"], value);
        assert_eq!(
            (notified.get(), events.borrow().len()),
            (notifications, announced)
        );
    }
    assert_eq!(
        events.borrow()[0].data["extension"],
        "ext.flutter.inspector.show"
    );
    assert_eq!(app.frame_requested(window), requested);
    events.borrow_mut().clear();

    invoke(&mut app, "structuredErrors", &[("enabled", "true")]).unwrap();
    events.borrow_mut().clear();
    let report = || {
        FlutterError::report_error(
            &FlutterErrorDetails::new("broken")
                .library("rendering library")
                .context(incular_core::ErrorDescription::new("during layout")),
        );
    };
    report();
    report();
    app.reassemble();
    report();
    // A handler that keeps the report to itself presents nothing.
    FlutterError::with_error_handler(|_| {}, report);
    let counts: Vec<_> = events
        .borrow()
        .iter()
        .map(|event| {
            assert_eq!(event.kind, "Flutter.Error");
            assert_eq!(
                event.data["description"],
                "Exception caught by rendering library"
            );
            event.data["errorsSinceReload"].clone()
        })
        .collect();
    assert_eq!(counts, [json!(0), json!(1), json!(0)]);
    invoke(&mut app, "structuredErrors", &[("enabled", "false")]).unwrap();
}

#[test]
fn an_element_that_left_the_tree_selects_nothing_and_still_serializes() {
    let shown = incular_runtime::Signal::new(true);
    let mut app = Application::new({
        let shown = shown.clone();
        move |_| {
            let name = if shown.get() { "a" } else { "b" };
            let stack = Stack::new([Widget::from(Text::new(name)).with_key(name)]);
            Directionality::new(TextDirection::Ltr, stack).into()
        }
    })
    .unwrap();
    frame(&mut app);
    let window = app.primary_window();
    let old = InspectorObject::Element(window, element(&app, window, "a"));
    assert!(app.set_inspector_selection(&old));
    let id = id(&mut app, window, "a", "group");
    shown.set(false);
    frame(&mut app);
    assert_eq!(app.inspector_selection(), None);
    let request = [("arg", id.as_str()), ("objectGroup", "group")];
    let node = call(&mut app, "getDetailsSubtree", &request);
    assert_eq!(node["description"], "DEFUNCT");
    let layout = [
        ("id", id.as_str()),
        ("groupName", "group"),
        ("subtreeDepth", "1"),
    ];
    assert!(call(&mut app, "getLayoutExplorerNode", &layout).is_object());

    let new = InspectorObject::Element(window, element(&app, window, "b"));
    assert!(app.set_inspector_selection(&new));
    assert!(app.inspector_selection().is_some());
    app.set_inspector_selection(&old);
    assert_eq!(app.inspector_selection(), None);
}

fn source_directory() -> String {
    std::path::Path::new(file!())
        .parent()
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn only_a_matching_project_root_marks_the_selected_widget() {
    let (mut app, window) = mount(abc);
    let b = InspectorObject::Element(window, element(&app, window, "b"));
    assert!(app.set_inspector_selection(&b));
    let directory = source_directory();
    let different = format!("{directory}/different");
    let prefixed = format!("invalid/{directory}");
    // `file!()` is relative here, so the URI spelling is checked on the roots.
    call(
        &mut app,
        "addPubRootDirectories",
        &[("arg0", "file:///project/app")],
    );
    assert_eq!(
        app.widget_inspector_service().project_roots().directories(),
        ["/project/app"]
    );
    for (roots, local) in [
        (vec![directory.as_str()], true),
        (vec![prefixed.as_str()], false),
        (vec![different.as_str()], false),
        (vec!["/invalid", directory.as_str()], true),
    ] {
        app.widget_inspector_service().project_roots_mut().reset();
        // One call at a time: a later call keeps the earlier roots.
        for root in &roots {
            call(&mut app, "addPubRootDirectories", &[("arg0", root)]);
        }
        let group = [("objectGroup", "group")];
        let node = call(&mut app, "getSelectedWidget", &group);
        assert_eq!(
            node.get("createdByLocalProject").is_some(),
            local,
            "{roots:?}"
        );
        let summary = call(&mut app, "getSelectedSummaryWidget", &group);
        let expected = if local {
            node["valueId"].clone()
        } else {
            Value::Null
        };
        assert_eq!(summary["valueId"], expected, "{roots:?}");
    }

    let texts = |app: &mut Application, parameters: &[(&str, &str)]| {
        let mut pending = vec![call(app, "getRootWidgetTree", parameters)];
        let mut found = Vec::new();
        while let Some(mut node) = pending.pop() {
            if let Some(Value::Array(children)) = node.get_mut("children").map(Value::take) {
                pending.extend(children);
            }
            // A keyed widget is described as `Text-[<'a'>]`.
            if node["description"]
                .as_str()
                .is_some_and(|description| description.starts_with("Text"))
            {
                found.push(node);
            }
        }
        found
    };
    for (previews, details) in [
        ("true", "true"),
        ("true", "false"),
        ("false", "true"),
        ("false", "false"),
    ] {
        let request = [
            ("groupName", "group"),
            ("withPreviews", previews),
            ("fullDetails", details),
        ];
        let found = texts(&mut app, &request);
        assert_eq!(found.len(), 3);
        for text in found {
            assert_eq!(text["createdByLocalProject"], json!(true));
            assert_eq!(text.get("textPreview").is_some(), previews == "true");
            assert_eq!(text.get("type").is_some(), details == "true");
        }
    }
}

#[test]
fn details_of_a_summary_node_end_at_the_text_the_summary_shows() {
    let (mut app, _) = mount(|| {
        let text = |value: &'static str| Widget::from(Text::new(value)).track_inspector_source();
        let row = Widget::from(Row::new([text("Hello, World")])).track_inspector_source();
        let column = Column::new([
            Widget::from(Padding::new(EdgeInsets::all(8.), row)).track_inspector_source(),
            Widget::from(Center::new(text("Hello, World!"))).track_inspector_source(),
        ]);
        let column = Widget::from(column).track_inspector_source();
        Widget::from(Directionality::new(TextDirection::Ltr, column)).track_inspector_source()
    });
    call(
        &mut app,
        "addPubRootDirectories",
        &[("arg0", &source_directory())],
    );
    let request = [
        ("groupName", "one"),
        ("isSummaryTree", "true"),
        ("withPreviews", "false"),
    ];
    let summary = call(&mut app, "getRootWidgetTree", &request);
    assert_eq!(
        descriptions(&summary),
        [
            "[root]",
            "Directionality",
            "Column",
            "Padding",
            "Row",
            "Text",
            "Center",
            "Text"
        ]
    );
    let padding = &summary["children"][0]["children"][0]["children"][0];
    let padding = padding["valueId"].as_str().unwrap();
    let request = [("arg", padding), ("objectGroup", "two")];
    let details = call(&mut app, "getDetailsSubtree", &request);
    let text = &details["children"][0]["children"][0];
    assert_eq!(text["description"], "Text");
    assert!(text.get("children").is_none(), "{text}");
}

//! Selection notifications and live retained render/element projection.
use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::{FlutterInspectorSelection, InspectorSelectionRuntimeMismatch, Runtime};
use incular_widgets::{Builder, Column, Directionality, Text, Widget, internal::ElementId};

fn scene(include_a: bool) -> Widget {
    let mut children = Vec::new();
    if include_a {
        children.push(
            Widget::from(Builder::new(|_| Widget::from(Text::new("a")).with_key("a")))
                .with_key("logical a"),
        );
    }
    children.push(Widget::from(Text::new("b")).with_key("b"));
    Directionality::new(TextDirection::Ltr, Column::new(children)).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn mounted() -> Runtime {
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    runtime
}

#[cfg(not(feature = "devtools"))]
#[test]
fn summary_without_creation_tracking_uses_the_regular_selection() {
    use incular_runtime::FlutterInspectorTarget;
    use incular_widgets::FlutterInspectorProjectRoots;

    let runtime = mounted();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let a = element(&runtime, "a");
    let target = FlutterInspectorTarget::for_element(&runtime, a).unwrap();
    assert!(selection.set_selection(&runtime, Some(target)).unwrap());
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.reset();
    assert_eq!(
        selection.selected_summary_element(&runtime, &roots),
        Some(a)
    );
    assert!(
        selection
            .selected_summary_diagnostics(&runtime, &roots)
            .is_some()
    );
}

fn element(runtime: &Runtime, key: &str) -> ElementId {
    runtime.tree().element_with_key(&key.into()).unwrap()
}

#[test]
fn each_candidate_or_selection_change_notifies_once_in_the_same_turn() {
    let runtime = mounted();
    let a = element(&runtime, "a");
    let b = element(&runtime, "b");
    let logical_a = element(&runtime, "logical a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let b_render = runtime.tree().render_id(b).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let observed = Rc::new(Cell::new(0));
    let listener = selection.add_listener({
        let observed = observed.clone();
        move || observed.set(observed.get() + 1)
    });

    selection
        .set_candidates(&runtime, vec![a_render, b_render])
        .unwrap();
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(observed.get(), 1);
    selection.set_index(&runtime, 1).unwrap();
    assert_eq!(selection.current_render(&runtime), Some(b_render));
    assert_eq!(selection.current_element(&runtime), Some(b));
    assert_eq!(observed.get(), 2);
    selection.clear();
    assert!(selection.candidates().is_empty());
    assert_eq!(selection.current_render(&runtime), None);
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(observed.get(), 3);

    assert!(
        selection
            .set_current_render(&runtime, Some(a_render))
            .unwrap()
    );
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(observed.get(), 4);
    assert!(
        selection
            .set_current_element(&runtime, Some(logical_a))
            .unwrap()
    );
    assert_eq!(selection.current_element(&runtime), Some(logical_a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(observed.get(), 5);
    assert!(
        !selection
            .set_current_element(&runtime, Some(logical_a))
            .unwrap()
    );
    assert_eq!(observed.get(), 5);
    drop(listener);
    selection.clear();
    assert_eq!(observed.get(), 5);
}

#[test]
fn removing_candidates_does_not_change_the_live_selection_or_notify() {
    let runtime = mounted();
    let a = element(&runtime, "a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let calls = Rc::new(Cell::new(0));
    let _subscription = selection.add_listener({
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    selection.set_candidates(&runtime, vec![a_render]).unwrap();
    selection.clear_candidates();
    assert!(selection.candidates().is_empty());
    assert_eq!(selection.index(), 0);
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(calls.get(), 1);

    selection.set_index(&runtime, 100).unwrap();
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(selection.current_render(&runtime), None);
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_retired_or_foreign_arena_handle_is_not_treated_as_live() {
    let mut runtime = mounted();
    let other = mounted();
    let a = element(&runtime, "a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    selection
        .set_current_render(&runtime, Some(a_render))
        .unwrap();
    assert_eq!(selection.current_render(&other), None);
    assert_eq!(selection.current_element(&other), None);
    assert_eq!(
        selection.set_current_element(&other, Some(element(&other, "a"))),
        Err(InspectorSelectionRuntimeMismatch)
    );
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(false))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(selection.current_render(&runtime), None);
    assert!(selection.set_current_element(&runtime, Some(a)).unwrap());
    assert_eq!(selection.current_render(&runtime), None);
}

#[test]
fn explicit_selection_projects_live_elements_renders_and_grouped_ids_once() {
    use incular_runtime::{FlutterInspectorTarget as Target, InspectorSelectionByIdError};
    use incular_widgets::{FlutterInspectorObjectError, FlutterInspectorObjects};

    let mut runtime = mounted();
    let other = mounted();
    let a = element(&runtime, "a");
    let b = element(&runtime, "b");
    let a_render = runtime.tree().render_id(a).unwrap();
    let b_render = runtime.tree().render_id(b).unwrap();
    let a_target = Target::for_element(&runtime, a).unwrap();
    let b_target = Target::for_render(&runtime, b_render).unwrap();
    let foreign = Target::for_element(&other, element(&other, "a")).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let notifications = Rc::new(Cell::new(0));
    let _listener = selection.add_listener({
        let notifications = notifications.clone();
        move || notifications.set(notifications.get() + 1)
    });

    assert!(!selection.set_selection(&runtime, None).unwrap());
    assert!(!selection.set_selection(&runtime, Some(foreign)).unwrap());
    assert_eq!(notifications.get(), 0);
    assert!(selection.set_selection(&runtime, Some(a_target)).unwrap());
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(notifications.get(), 1);

    assert!(selection.set_selection(&runtime, Some(b_target)).unwrap());
    assert_eq!(selection.current_element(&runtime), Some(b));
    assert_eq!(selection.current_render(&runtime), Some(b_render));
    assert_eq!(notifications.get(), 2);
    assert!(!selection.set_selection(&runtime, None).unwrap());
    assert!(!selection.set_selection(&runtime, Some(foreign)).unwrap());
    assert_eq!(notifications.get(), 2);
    assert_eq!(selection.current_render(&runtime), Some(b_render));

    let mut objects = FlutterInspectorObjects::default();
    let retained_a = Rc::new(a_target);
    let id = objects.to_id(Some(&retained_a), "editor");
    assert_eq!(objects.to_id(Some(&retained_a), "preview"), id);
    objects.dispose_group("editor");
    assert_eq!(
        selection.set_selection_by_id(&runtime, &objects, id),
        Ok(true)
    );
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(notifications.get(), 3);
    assert_eq!(
        selection.set_selection_by_id(&runtime, &objects, id),
        Ok(false)
    );
    assert_eq!(notifications.get(), 3);

    selection
        .set_candidates(&runtime, vec![b_render, a_render])
        .unwrap();
    assert_eq!(selection.current_element(&runtime), Some(b));
    let before = notifications.get();
    assert_eq!(
        selection.set_selection_by_id(&runtime, &objects, id),
        Ok(true)
    );
    assert!(selection.candidates().is_empty());
    assert_eq!(notifications.get(), before + 1);
    assert_eq!(selection.current_element(&runtime), Some(a));

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(false))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(selection.current_element(&runtime), None);
    assert!(selection.set_selection(&runtime, Some(b_target)).unwrap());
    let before = notifications.get();
    assert_eq!(
        selection.set_selection_by_id(&runtime, &objects, id),
        Ok(false)
    );
    assert_eq!(selection.current_element(&runtime), Some(b));
    assert_eq!(notifications.get(), before);
    objects.dispose_group("preview");
    assert_eq!(
        selection.set_selection_by_id(&runtime, &objects, id),
        Err(InspectorSelectionByIdError::Reference(
            FlutterInspectorObjectError::UnknownId
        ))
    );
    assert_eq!(selection.current_element(&runtime), Some(b));
    assert_eq!(notifications.get(), before);
}

#[test]
fn source_lookup_projects_elements_but_leaves_other_references_unchanged() {
    use incular_runtime::{FlutterInspectorTarget as Target, InspectorSelectionByIdError};
    use incular_widgets::{FlutterInspectorObjectError, FlutterInspectorObjects};
    use std::any::Any;

    let mut runtime = mounted();
    let other = mounted();
    let a = element(&runtime, "a");
    let descriptor = Widget::from(Text::new("a")).with_key("a");
    let widget: Rc<dyn Any> = Rc::new(descriptor.clone());
    let target: Rc<dyn Any> = Rc::new(Target::for_element(&runtime, a).unwrap());
    let render: Rc<dyn Any> =
        Rc::new(Target::for_render(&runtime, runtime.tree().render_id(a).unwrap()).unwrap());
    let mut objects: FlutterInspectorObjects = FlutterInspectorObjects::default();
    let direct = objects.to_id(Some(&widget), "source");
    let element_id = objects.to_id(Some(&target), "source");
    let render_id = objects.to_id(Some(&render), "source");
    let before = runtime.tree().diagnostics();
    let lookup = Target::to_object_for_source_location;
    assert!(Rc::ptr_eq(
        &lookup(&runtime, &objects, direct).unwrap().unwrap(),
        &widget
    ));
    assert!(Rc::ptr_eq(
        &lookup(&runtime, &objects, render_id).unwrap().unwrap(),
        &render
    ));
    let projected = lookup(&runtime, &objects, element_id).unwrap().unwrap();
    assert!(projected.is::<Widget>());
    assert_eq!(projected.downcast_ref::<Widget>(), Some(&descriptor));
    assert!(matches!(
        lookup(&other, &objects, element_id),
        Err(InspectorSelectionByIdError::Runtime(
            InspectorSelectionRuntimeMismatch
        ))
    ));
    let after = runtime.tree().diagnostics();
    assert_eq!(
        (after.layouts, after.rebuilds),
        (before.layouts, before.rebuilds)
    );

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(false))
        .unwrap();
    frame(&mut runtime);
    assert!(lookup(&runtime, &objects, element_id).unwrap().is_none());
    objects.dispose_group("source");
    for id in [direct, element_id, render_id] {
        assert!(matches!(
            lookup(&runtime, &objects, id),
            Err(InspectorSelectionByIdError::Reference(
                FlutterInspectorObjectError::UnknownId
            ))
        ));
    }
}

#[cfg(all(feature = "devtools", debug_assertions, unix))]
mod tracked_project_roots {
    use super::*;
    use incular_config::EdgeInsets;
    use incular_runtime::FlutterInspectorTarget;
    use incular_widgets::{Container, FlutterInspectorProjectRoots};

    include!(concat!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"),
        "/tests/support/flutter_inspector_creation_site.rs"
    ));

    mod local_project {
        include!(concat!(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"),
            "/tests/support/local_project/creation_site.rs"
        ));
    }

    mod other_project {
        include!(concat!(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"),
            "/tests/support/foreign_project/creation_site.rs"
        ));
    }

    fn details(
        runtime: &Runtime,
        selected: &FlutterInspectorSelection,
        roots: &FlutterInspectorProjectRoots,
    ) -> serde_json::Map<String, serde_json::Value> {
        selected
            .selected_element_diagnostics(runtime, roots)
            .unwrap()
            .to_json(
                incular_core::DiagnosticsSerializationOptions::default(),
                &(),
            )
    }

    #[test]
    fn a_selected_tracked_node_follows_live_project_roots_without_rebuilding() {
        let (label, source) = tracked_label();
        assert!(std::path::Path::new(source).is_absolute(), "{source}");
        let root = source.rsplit_once('/').unwrap().0;
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                Container::with_child(label).padding(EdgeInsets::all(8.)),
            )
            .into(),
        )
        .unwrap();
        frame(&mut runtime);
        let label = element(&runtime, "tracked");
        let padding = runtime.tree().parent(label).unwrap();
        let render = runtime.tree().render_id(label);
        let mut selection = FlutterInspectorSelection::new(&runtime);
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        assert_eq!(selection.selected_element_is_local(&runtime, &roots), None);
        assert!(
            selection
                .selected_element_diagnostics(&runtime, &roots)
                .is_none()
        );
        let label_target = FlutterInspectorTarget::for_element(&runtime, label).unwrap();
        assert!(
            selection
                .set_selection(&runtime, Some(label_target))
                .unwrap()
        );
        let before = runtime.tree().diagnostics();

        let correct_uri = format!("file://{root}");
        let false_prefix = format!("/invalid{root}");
        let false_suffix = format!("{root}/different");
        for (paths, local) in [
            (vec![], false),
            (vec![root], true),
            (vec![false_prefix.as_str()], false),
            (vec![correct_uri.as_str()], true),
            (vec![false_suffix.as_str()], false),
            (vec![false_prefix.as_str(), root], true),
        ] {
            roots.reset();
            roots.add(paths);
            assert_eq!(
                selection.selected_element_is_local(&runtime, &roots),
                Some(local)
            );
            let json = details(&runtime, &selection, &roots);
            assert_eq!(json["creationLocation"]["file"], source);
            assert!(json["creationLocation"]["line"].as_u64().unwrap() > 0);
            assert!(json["creationLocation"]["column"].as_u64().unwrap() > 0);
            assert_eq!(
                json.get("createdByLocalProject")
                    .and_then(|field| field.as_bool()),
                local.then_some(true)
            );
        }
        roots.remove([false_prefix.as_str()]);
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(true)
        );
        roots.remove([correct_uri.as_str()]);
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(false)
        );
        roots.add([root]);
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(true)
        );

        // The generated node has its own framework call site. It must
        // never inherit the application's tracked child's location.
        let padding = FlutterInspectorTarget::for_element(&runtime, padding).unwrap();
        assert!(selection.set_selection(&runtime, Some(padding)).unwrap());
        let generated = details(&runtime, &selection, &roots);
        let location = generated
            .get("creationLocation")
            .expect("Container padding records its own creation site");
        let framework_source = location["file"].as_str().unwrap();
        assert!(framework_source.ends_with("incular-widgets/src/layout/container.rs"));
        assert!(location["line"].as_u64().unwrap() > 0);
        assert!(location["column"].as_u64().unwrap() > 0);
        assert!(generated.get("createdByLocalProject").is_none());
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(false)
        );
        assert_eq!(
            selection.selected_element_is_local(&runtime, &FlutterInspectorProjectRoots::default()),
            Some(false),
            "framework nodes are not app-authored by default",
        );
        let framework_root = framework_source.rsplit_once("/src/").unwrap().0;
        roots.reset();
        roots.add([framework_root]);
        assert_eq!(
            details(&runtime, &selection, &roots)["createdByLocalProject"],
            true
        );
        assert!(
            selection
                .set_selection(&runtime, Some(label_target))
                .unwrap()
        );
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(false)
        );
        roots.add([root]);
        assert_eq!(
            selection.selected_element_is_local(&runtime, &roots),
            Some(true)
        );
        assert_eq!(
            details(&runtime, &selection, &roots)["createdByLocalProject"],
            true
        );
        assert!(selection.set_selection(&runtime, Some(padding)).unwrap());
        let generated = details(&runtime, &selection, &roots);
        assert_eq!(generated["createdByLocalProject"], true);
        assert_eq!(generated["creationLocation"]["file"], framework_source);
        assert_eq!(runtime.tree().render_id(label), render);
        let after = runtime.tree().diagnostics();
        assert_eq!(after.layouts, before.layouts);
        assert_eq!(after.rebuilds, before.rebuilds);
    }

    #[test]
    fn repeated_root_adds_and_unrelated_removals_update_the_live_selected_json() {
        let (label, source) = tracked_label();
        let path = source.rsplit_once('/').unwrap().0;
        let uri = format!("file://{path}");
        let unrelated = format!("/unrelated{path}");
        let wrong_suffix = format!("{path}/different");
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, label).into()).unwrap();
        frame(&mut runtime);
        let label = element(&runtime, "tracked");
        let target = FlutterInspectorTarget::for_element(&runtime, label).unwrap();
        let mut selection = FlutterInspectorSelection::new(&runtime);
        assert!(selection.set_selection(&runtime, Some(target)).unwrap());
        let assert_local = |roots: &FlutterInspectorProjectRoots, expected: bool| {
            let json = details(&runtime, &selection, roots);
            assert_eq!(json["creationLocation"]["file"], source);
            assert_eq!(
                json.get("createdByLocalProject")
                    .and_then(|field| field.as_bool()),
                expected.then_some(true)
            );
        };

        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        roots.add([wrong_suffix.as_str(), unrelated.as_str()]);
        assert_local(&roots, false);
        roots.add([uri.as_str()]);
        assert_local(&roots, true);
        roots.remove([unrelated.as_str()]);
        assert_local(&roots, true);
        roots.add([path, uri.as_str(), unrelated.as_str()]);
        assert_local(&roots, true);
        roots.remove([path]);
        assert_local(&roots, false);

        roots.reset();
        roots.add([path]);
        roots.add([unrelated.as_str()]);
        assert_local(&roots, true);
        roots.remove([unrelated.as_str()]);
        assert_local(&roots, true);
    }

    #[test]
    fn a_tracked_child_from_a_separate_source_root_does_not_inherit_parent_classification() {
        let (child, child_file) = other_project::paragraph();
        let (parent, parent_file) = local_project::parent(child);
        let parent_root = parent_file.rsplit_once('/').unwrap().0;
        let child_root = child_file.rsplit_once('/').unwrap().0;
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, parent).into()).unwrap();
        frame(&mut runtime);
        let parent = element(&runtime, "tracked-parent");
        let child = element(&runtime, "foreign-paragraph");
        assert_eq!(runtime.tree().parent(child), Some(parent));

        let mut selection = FlutterInspectorSelection::new(&runtime);
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        for (paths, expected) in [
            (vec![parent_root], [true, false]),
            (vec![child_root], [false, true]),
            (vec![child_root, parent_root], [true, true]),
        ] {
            roots.reset();
            roots.add(paths);
            for ((element, file), local) in [(parent, parent_file), (child, child_file)]
                .into_iter()
                .zip(expected)
            {
                let target = FlutterInspectorTarget::for_element(&runtime, element).unwrap();
                let _ = selection.set_selection(&runtime, Some(target)).unwrap();
                let json = details(&runtime, &selection, &roots);
                assert_eq!(json["creationLocation"]["file"], file);
                assert_eq!(
                    json.get("createdByLocalProject")
                        .and_then(|field| field.as_bool()),
                    local.then_some(true)
                );
            }
        }
    }

    #[test]
    fn summary_selection_finds_a_local_ancestor_without_changing_the_live_selection() {
        let (child, child_file) = other_project::paragraph();
        let (parent, parent_file) = local_project::parent(child);
        let parent_root = parent_file.rsplit_once('/').unwrap().0;
        let child_root = child_file.rsplit_once('/').unwrap().0;
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, parent).into()).unwrap();
        frame(&mut runtime);
        let parent = element(&runtime, "tracked-parent");
        let child = element(&runtime, "foreign-paragraph");
        let mut selection = FlutterInspectorSelection::new(&runtime);
        let target = FlutterInspectorTarget::for_element(&runtime, child).unwrap();
        assert!(selection.set_selection(&runtime, Some(target)).unwrap());
        let notifications = Rc::new(Cell::new(0));
        let _listener = selection.add_listener({
            let notifications = notifications.clone();
            move || notifications.set(notifications.get() + 1)
        });
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        assert_eq!(selection.selected_summary_element(&runtime, &roots), None);
        assert!(
            selection
                .selected_summary_diagnostics(&runtime, &roots)
                .is_none()
        );
        let before = runtime.tree().diagnostics();
        let render = selection.current_render(&runtime);
        let assert_projection = |roots: &FlutterInspectorProjectRoots, expected, file| {
            assert_eq!(
                selection.selected_summary_element(&runtime, roots),
                Some(expected)
            );
            let json = selection
                .selected_summary_diagnostics(&runtime, roots)
                .unwrap()
                .to_json(
                    incular_core::DiagnosticsSerializationOptions::default(),
                    &(),
                );
            assert_eq!(json["creationLocation"]["file"], file);
            assert_eq!(json["createdByLocalProject"], true);
            assert_eq!(
                details(&runtime, &selection, roots)["creationLocation"]["file"],
                child_file
            );
            assert_eq!(selection.current_element(&runtime), Some(child));
        };
        roots.add([parent_root]);
        assert_projection(&roots, parent, parent_file);
        roots.add([child_root]);
        assert_projection(&roots, child, child_file);
        roots.remove([child_root]);
        assert_eq!(
            selection.selected_summary_element(&runtime, &roots),
            Some(parent)
        );
        roots.remove([parent_root]);
        assert_eq!(selection.selected_summary_element(&runtime, &roots), None);
        assert_eq!(selection.current_render(&runtime), render);
        assert_eq!(notifications.get(), 0);
        let after = runtime.tree().diagnostics();
        assert_eq!(
            (after.layouts, after.rebuilds),
            (before.layouts, before.rebuilds)
        );
    }

    #[test]
    fn either_kind_of_selection_reports_the_actual_local_or_foreign_creation_site_once() {
        let (foreign, foreign_file) = other_project::paragraph();
        let (local, local_file) = local_project::stack(foreign);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, local).into()).unwrap();
        frame(&mut runtime);
        let local = element(&runtime, "tracked-local-stack");
        let foreign = element(&runtime, "foreign-paragraph");
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        roots.add([local_file.rsplit_once('/').unwrap().0]);
        for (target, file, should_be_local) in
            [(local, local_file, true), (foreign, foreign_file, false)]
        {
            let render = runtime.tree().render_id(target).unwrap();
            let site = runtime.tree().element_creation_site(target).unwrap();
            for handle in [
                FlutterInspectorTarget::for_element(&runtime, target).unwrap(),
                FlutterInspectorTarget::for_render(&runtime, render).unwrap(),
            ] {
                let mut selection = FlutterInspectorSelection::new(&runtime);
                let notifications = Rc::new(Cell::new(0));
                let _listener = selection.add_listener({
                    let notifications = notifications.clone();
                    move || notifications.set(notifications.get() + 1)
                });
                assert!(selection.set_selection(&runtime, Some(handle)).unwrap());
                assert_eq!(notifications.get(), 1);
                assert_eq!(selection.current_element(&runtime), Some(target));
                assert_eq!(selection.current_render(&runtime), Some(render));
                let json = details(&runtime, &selection, &roots);
                assert_eq!(json["creationLocation"]["file"], file);
                assert_eq!(json["creationLocation"]["line"], site.line());
                assert_eq!(json["creationLocation"]["column"], site.column());
                assert_eq!(
                    json.get("createdByLocalProject")
                        .and_then(|value| value.as_bool()),
                    should_be_local.then_some(true)
                );
                assert_eq!(notifications.get(), 1);
            }
        }
    }

    #[test]
    fn summary_children_follow_live_roots_and_promote_only_visible_local_nodes() {
        use incular_widgets::{DisableWidgetInspectorScope, EnableWidgetInspectorScope};

        let (foreign, foreign_file) = other_project::paragraph();
        let hidden = DisableWidgetInspectorScope::new(Column::new([
            local_project::local_text("hidden"),
            EnableWidgetInspectorScope::new(local_project::local_text("visible")).into(),
        ]));
        let (stack, local_file) = local_project::stack(
            Column::new([foreign, hidden.into(), local_project::local_text("last")]).into(),
        );
        let mut runtime = Runtime::new(
            Directionality::new(TextDirection::Ltr, Builder::new(move |_| stack.clone())).into(),
        )
        .unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        let root = tree.root().unwrap();
        let stack = element(&runtime, "tracked-local-stack");
        let foreign = element(&runtime, "foreign-paragraph");
        let before = tree.diagnostics();
        let mut roots = FlutterInspectorProjectRoots::default();
        roots.reset();
        assert!(
            tree.devtools_inspector_summary_children(root, &roots)
                .unwrap()
                .is_empty()
        );
        assert!(!tree.devtools_inspector_children(root).unwrap().is_empty());

        let local_dir = local_file.rsplit_once('/').unwrap().0;
        roots.add([format!("file://{local_dir}")]);
        let next = tree
            .devtools_inspector_summary_children(root, &roots)
            .unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(Some(next[0].id), tree.devtools_id_for_element(stack));
        let children = tree
            .devtools_inspector_summary_children(stack, &roots)
            .unwrap();
        assert_eq!(
            children
                .iter()
                .map(|node| node.label.as_deref())
                .collect::<Vec<_>>(),
            [Some("visible"), Some("last")]
        );
        assert!(
            tree.devtools_inspector_children(stack)
                .unwrap()
                .iter()
                .any(|node| node.type_name == "Column")
        );

        roots.reset();
        roots.add([foreign_file.rsplit_once('/').unwrap().0]);
        let next = tree
            .devtools_inspector_summary_children(root, &roots)
            .unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(Some(next[0].id), tree.devtools_id_for_element(foreign));
        let after = tree.diagnostics();
        assert_eq!(
            (after.layouts, after.rebuilds),
            (before.layouts, before.rebuilds)
        );
    }
}

use incular_config::{Constraints, TextDirection};
use incular_core::{DiagnosticLevel, FlutterError, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayEntryId};
use incular_runtime::Runtime;
use incular_widgets::{
    AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewRequest, Builder,
    Directionality, LookupBoundary, SizedBox, Stack, Text, View, ViewAnchor, ViewId, Widget,
    internal::WidgetTree,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn lookup_error(result: Result<Overlay, FlutterError>) -> FlutterError {
    match result {
        Ok(_) => panic!("the lookup unexpectedly found an Overlay"),
        Err(error) => error,
    }
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn capture_error(
    overlay: Option<Overlay>,
    lookup: impl Fn(&incular_widgets::BuildContext<'_>) -> FlutterError + 'static,
) -> FlutterError {
    let captured = Rc::new(RefCell::new(None));
    let probe = Builder::new({
        let captured = captured.clone();
        move |context| {
            *captured.borrow_mut() = Some(lookup(context));
            SizedBox::shrink().into()
        }
    });
    let widget = if let Some(overlay) = overlay {
        overlay.insert(OverlayEntry::new(LookupBoundary::new(probe)));
        overlay.host()
    } else {
        probe.into()
    };
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    runtime.tree().verify_invariants().unwrap();
    let result = captured.borrow_mut().take().unwrap();
    result
}

#[test]
fn maybe_of_reads_the_exact_provider_without_subscribing() {
    let old = Overlay::new();
    let identity = old.insert(OverlayEntry::new(SizedBox::shrink()));
    let replacement = Overlay::new();
    replacement.insert(OverlayEntry::new(SizedBox::shrink()));
    let received = Rc::new(RefCell::new(Vec::new()));
    let child: Widget = Builder::new({
        let received = received.clone();
        move |context| {
            received.borrow_mut().push(Overlay::maybe_of(context));
            SizedBox::shrink().into()
        }
    })
    .into();
    let mut tree = WidgetTree::new();
    tree.mount(child.clone()).unwrap();
    tree.layout(bounds()).unwrap();
    assert!(received.borrow_mut().pop().unwrap().is_none());
    let mut tree = WidgetTree::new();

    let root = tree
        .mount(Widget::environment_scope(old, child.clone()))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(received.borrow().len(), 1);
    assert_eq!(
        received.borrow()[0].as_ref().unwrap().entries()[0].id(),
        identity
    );
    tree.update(root, Widget::environment_scope(replacement, child))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(
        received.borrow().len(),
        1,
        "lookup must not add an invalidation edge"
    );
}

#[test]
fn a_missing_overlay_error_names_the_requiring_widget_and_context_with_a_hint() {
    let error = capture_error(None, |context| {
        let required = Widget::from(Text::new("requires an overlay"));
        lookup_error(Overlay::of_with_debug_context(
            context,
            false,
            Some(&required),
        ))
    });
    assert_eq!(error.diagnostics().len(), 5);
    let parts = error.diagnostics();
    assert_eq!(parts[0].as_str(), "No Overlay widget found.");
    assert_eq!(
        parts[1].as_str(),
        "Text widgets require an Overlay widget ancestor for correct operation."
    );
    assert_eq!(parts[2].level(), DiagnosticLevel::Hint);
    assert!(
        parts[2]
            .as_str()
            .contains("include a WidgetsApp or Navigator widget")
    );
    assert_eq!(
        parts[3].to_diagnostics_node().node_type(),
        "DiagnosticsProperty<Widget>"
    );
    assert_eq!(
        parts[4].to_diagnostics_node().node_type(),
        "DiagnosticsProperty<Element>"
    );
    assert!(
        normalized(&error.to_string_deep()).ends_with(
            "The context from which that widget was searching for an overlay was: Builder"
        )
    );
}

#[test]
fn a_lookup_boundary_reports_the_hidden_overlay_rather_than_claiming_none_exists() {
    let error = capture_error(Some(Overlay::new()), |context| {
        assert!(
            context.find::<Overlay>().is_some(),
            "a real outer Overlay is mounted"
        );
        assert!(Overlay::maybe_of(context).is_none());
        assert!(Overlay::maybe_root_of(context).is_none());
        lookup_error(Overlay::of(context))
    });
    assert_eq!(error.diagnostics().len(), 5);
    assert_eq!(
        error.diagnostics()[0].as_str(),
        "No Overlay widget found within the closest LookupBoundary."
    );
    assert_eq!(
        error.diagnostics()[1].as_str(),
        "There is an ancestor Overlay widget, but it is hidden by a LookupBoundary."
    );
    let formatted = normalized(&error.to_string_deep());
    assert!(
        formatted
            .contains("Some widgets require an Overlay widget ancestor for correct operation.")
    );
    assert!(
        formatted.ends_with(
            "The context from which that widget was searching for an overlay was: Builder"
        )
    );
}

#[cfg(debug_assertions)]
#[test]
fn the_debug_overlay_check_reports_the_ancestry_that_was_actually_searched() {
    let error = capture_error(Some(Overlay::new()), |context| {
        Overlay::debug_check_has_overlay(context).unwrap_err()
    });
    let text = normalized(&error.to_string_deep());
    for expected in [
        "No Overlay widget found within the closest LookupBoundary.",
        "There is an ancestor Overlay widget, but it is hidden by a LookupBoundary.",
        "Builder widgets require an Overlay widget ancestor within the closest LookupBoundary.",
        "An overlay lets widgets float on top of other widget children.",
        "To introduce an Overlay widget, you can either directly include one, or use a widget that contains an Overlay itself, such as a Navigator or WidgetsApp.",
        "The specific widget that could not find a Overlay ancestor was: Builder",
        "The ancestors of this widget were: LookupBoundary",
    ] {
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn nearest_and_root_overlay_lookup_stay_within_the_current_boundary() {
    let outer = Overlay::new();
    let inner = Overlay::new();
    let third = Overlay::new();
    let outer_id = outer.insert(OverlayEntry::new(SizedBox::shrink()));
    let inner_id = inner.insert(OverlayEntry::new(SizedBox::shrink()));
    let third_id = third.insert(OverlayEntry::new(SizedBox::shrink()));
    type Found = Rc<RefCell<Vec<(&'static str, (OverlayEntryId, OverlayEntryId))>>>;
    let got: Found = Rc::default();
    let check = |got: &Found, label| -> Widget {
        let got = got.clone();
        Builder::new(move |cx| {
            let near = Overlay::of(cx).ok().unwrap();
            let root = Overlay::maybe_root_of(cx).unwrap();
            got.borrow_mut()
                .push((label, (near.entries()[0].id(), root.entries()[0].id())));
            SizedBox::shrink().into()
        })
        .into()
    };
    third.insert(OverlayEntry::new(check(&got, "third")));
    inner.insert(OverlayEntry::new(Stack::new([
        check(&got, "inner"),
        third.host(),
    ])));
    outer.insert(OverlayEntry::new(Stack::new([
        check(&got, "outer"),
        LookupBoundary::new(inner.host()).into(),
    ])));
    let mut runtime = Runtime::new(outer.host()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let got = got.borrow();
    let ids = |label| got.iter().find(|(tag, _)| *tag == label).unwrap().1;
    assert_eq!(ids("outer"), (outer_id, outer_id));
    assert_eq!(ids("inner"), (inner_id, inner_id));
    assert_eq!(ids("third"), (third_id, inner_id));
}

#[derive(Default)]
struct ViewHost(RefCell<Option<AuxiliaryViewRequest>>);

impl AuxiliaryViewHost for ViewHost {
    fn create(
        &self,
        request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        let view_id = request.view_id;
        self.0.replace(Some(request));
        Ok(AuxiliaryViewHandle { view_id, token: 1 })
    }
    fn update(
        &self,
        _: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
    ) -> Result<(), AuxiliaryViewError> {
        self.0.replace(Some(request));
        Ok(())
    }
    fn dispose(&self, _: AuxiliaryViewHandle) {
        self.0.borrow_mut().take();
    }
}

#[test]
fn a_host_overlay_is_not_inherited_by_an_actual_auxiliary_view_request() {
    let overlay = Overlay::new();
    let host = Rc::new(ViewHost::default());
    let anchor_found = Rc::new(Cell::new(None));
    let side_before = Rc::new(Cell::new(None));
    let side_inside = Rc::new(Cell::new(None));
    let view_id = ViewId::new(21);
    let side = Builder::new({
        let side_before = side_before.clone();
        let side_inside = side_inside.clone();
        move |context| {
            side_before.set(Some(Overlay::maybe_of(context).is_some()));
            View::new(
                view_id,
                Builder::new({
                    let side_inside = side_inside.clone();
                    move |context| {
                        assert_eq!(View::maybe_of(context).unwrap().id, view_id);
                        side_inside.set(Some(Overlay::maybe_of(context).is_some()));
                        SizedBox::shrink().into()
                    }
                }),
            )
            .into()
        }
    });
    let anchor = Builder::new({
        let anchor_found = anchor_found.clone();
        let host = host.clone();
        move |context| {
            anchor_found.set(Some(Overlay::maybe_of(context).is_some()));
            ViewAnchor::with_view(View::new(view_id, side.clone()), SizedBox::shrink())
                .host(host.clone())
                .into()
        }
    });
    overlay.insert(OverlayEntry::new(anchor));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(anchor_found.get(), Some(true));
    let request = host
        .0
        .borrow()
        .clone()
        .expect("retained ViewAnchor opens an auxiliary view");
    assert_eq!(request.view_id, view_id);

    let mut auxiliary = Runtime::new(request.child).unwrap();
    auxiliary.run_frame(bounds()).unwrap();
    assert_eq!(side_before.get(), Some(false));
    assert_eq!(side_inside.get(), Some(false));
}

#[test]
fn an_unmounted_overlay_handle_rejects_inserts_before_checking_the_entry_owner() {
    let original = Overlay::new();
    let successor = Overlay::new();
    let old_context = Rc::new(RefCell::new(None));
    let new_context = Rc::new(RefCell::new(None));
    for (model, receiver) in [(&original, &old_context), (&successor, &new_context)] {
        model.insert(OverlayEntry::from_builder({
            let receiver = receiver.clone();
            move |context| {
                *receiver.borrow_mut() = Overlay::maybe_of(context);
                SizedBox::shrink().into()
            }
        }));
    }

    let epoch = Rc::new(Cell::new(0_u64));
    let mut runtime = Runtime::new(Widget::stateful_builder(epoch.clone(), {
        let epoch = epoch.clone();
        let first = original.host();
        let second = successor.host();
        move |_| {
            if epoch.get() == 0 {
                first.clone()
            } else {
                SizedBox::expand().child(second.clone()).into()
            }
        }
    }))
    .unwrap();
    runtime.run_frame(bounds()).unwrap();

    let old = old_context.borrow().as_ref().unwrap().clone();
    let entry = OverlayEntry::from_builder(|_| SizedBox::shrink().into());
    assert_eq!(
        old.try_insert_with_diagnostics(entry.clone()).unwrap(),
        entry.id()
    );
    let error = old.try_insert_with_diagnostics(entry.clone()).unwrap_err();
    assert_eq!(
        error.diagnostics()[0].as_str(),
        "The specified entry is already present in the target Overlay."
    );
    let text = normalized(&error.to_string_deep());
    assert!(text.contains("The OverlayEntry was"));
    assert!(text.contains("The Overlay the OverlayEntry was trying to insert to was"));

    epoch.set(1);
    runtime.run_frame(bounds()).unwrap();
    let disposed = old.try_insert_with_diagnostics(entry.clone()).unwrap_err();
    assert_eq!(
        disposed.diagnostics()[0].as_str(),
        "Attempted to insert an OverlayEntry to an already disposed Overlay."
    );
    assert!(
        normalized(&disposed.to_string_deep())
            .contains("The Overlay the OverlayEntry was trying to insert to was")
    );
    let next = new_context.borrow().as_ref().unwrap().clone();
    let different = next.try_insert_with_diagnostics(entry.clone()).unwrap_err();
    assert_eq!(
        different.diagnostics()[0].as_str(),
        "The specified entry is already present in a different Overlay."
    );
    let text = normalized(&different.to_string_deep());
    for heading in [
        "The OverlayEntry was",
        "The Overlay the OverlayEntry was trying to insert to was",
        "The OverlayEntry's current Overlay was",
    ] {
        assert!(text.contains(heading));
    }

    entry.try_remove().unwrap();
    entry.try_dispose().unwrap();

    // Incular's separately held collection remains usable offscreen.
    let detached = OverlayEntry::new(SizedBox::shrink());
    assert_eq!(original.try_insert(detached.clone()), Ok(detached.id()));
    assert!(!detached.mounted());
    runtime.tree().verify_invariants().unwrap();
}

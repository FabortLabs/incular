use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_controls::widget_previews::PreviewSearchControls;
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Column, Directionality, FocusNode, Text, TextSelection, Widget,
    widget_previews::search::{PreviewSearch, PreviewSearchField as Field},
};

const EDITOR: &str = "preview.search.editor";
const CLEAR: &str = "preview.search.clear";
const FILTERS: &str = "preview.search.filters";

struct Fixture {
    runtime: Runtime,
    search: PreviewSearch,
    focus: FocusNode,
    notices: Rc<RefCell<Vec<&'static str>>>,
}

impl Fixture {
    fn new() -> Self {
        let search = PreviewSearch::default();
        let focus = FocusNode::new();
        let notices = Rc::new(RefCell::new(Vec::new()));
        let toolbar = PreviewSearchControls::new(search.clone())
            .focus_node(focus.clone())
            .on_last_field({
                let notices = notices.clone();
                move |notice| notices.borrow_mut().push(notice)
            });
        let panel = Builder::new({
            let search = search.clone();
            move |_| {
                let matcher = search.matcher();
                Column::new(
                    ["My Awesome Widget", "Other Widget"]
                        .into_iter()
                        .filter_map(|name| {
                            matcher
                                .matches("group", Some(name), "file:///preview.rs", "sample")
                                .then(|| Widget::from(Text::new(name)))
                        }),
                )
                .into()
            }
        });
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                Column::new([Widget::from(toolbar), panel.into()]),
            )
            .into(),
        )
        .unwrap();
        runtime.set_platform_semantics_enabled(true);
        let mut this = Self {
            runtime,
            search,
            focus,
            notices,
        };
        this.frame();
        this
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(400., 140.)))
            .unwrap();
    }

    fn has_key(&self, key: &str) -> bool {
        self.runtime.tree().element_with_key(&key.into()).is_some()
    }

    fn tap(&mut self, key: &str) {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&key.into()).unwrap();
        let bounds = tree.element_bounds(id).unwrap();
        let position = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self
                .runtime
                .handle_input(InputEvent::Pointer { position, phase });
        }
    }

    fn shows(&self, label: &str) -> bool {
        self.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    }
}

#[test]
fn typing_and_clearing_use_one_query_and_restore_results_without_losing_focus() {
    let mut scene = Fixture::new();
    assert!(scene.has_key(EDITOR));
    assert!(!scene.has_key(CLEAR));
    assert!(scene.shows("My Awesome Widget") && scene.shows("Other Widget"));
    scene.tap(EDITOR);
    assert!(scene.focus.has_focus());
    let _ = scene
        .runtime
        .handle_input(InputEvent::Text("My Awesome Widget".to_owned()));
    scene.frame();
    assert_eq!(scene.search.query(), "My Awesome Widget");
    assert!(scene.has_key(CLEAR));
    assert!(
        scene
            .runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.state.tooltip.as_deref() == Some("Clear search"))
    );
    assert!(scene.shows("My Awesome Widget"));
    assert!(!scene.shows("Other Widget"));
    scene.tap(CLEAR);
    scene.frame();
    assert_eq!(scene.search.query(), "");
    assert!(!scene.has_key(CLEAR));
    assert!(scene.focus.has_focus());
    assert!(scene.shows("My Awesome Widget") && scene.shows("Other Widget"));
    let _ = scene
        .runtime
        .handle_input(InputEvent::Text("other".to_owned()));
    scene.frame();
    assert_eq!(scene.search.query(), "other");
    assert!(scene.shows("Other Widget") && !scene.shows("My Awesome Widget"));
}

#[test]
fn a_programmatic_query_updates_the_buffer_and_moves_the_selection_to_its_end() {
    let mut scene = Fixture::new();
    scene.tap(EDITOR);
    scene.search.set_query("  awesome  ");
    scene.frame();
    let editor = scene.search.editing_controller();
    assert_eq!(editor.text(), "  awesome  ");
    assert_eq!(editor.selection(), TextSelection::collapsed(11));
    assert!(scene.shows("My Awesome Widget") && !scene.shows("Other Widget"));
    editor.set_selection(TextSelection::collapsed(2));
    scene.search.set_query("  awesome  ");
    assert_eq!(editor.selection(), TextSelection::collapsed(2));
}

#[test]
fn search_checks_only_active_fields_and_never_disables_the_last_field() {
    let search = PreviewSearch::default();
    search.set_query("  PACKAGE  ");
    assert!(
        search
            .matcher()
            .matches("group", None, "file:///demo.rs", "demo_package")
    );
    assert!(search.toggle_field(Field::Package));
    assert!(
        !search
            .matcher()
            .matches("group", None, "file:///demo.rs", "demo_package")
    );
    assert!(search.toggle_field(Field::Group));
    assert!(search.toggle_field(Field::Script));
    assert!(!search.toggle_field(Field::Name));
    assert!(search.field_enabled(Field::Name));
    assert!(
        search
            .matcher()
            .matches("group", Some("Package view"), "", "")
    );
}

#[test]
fn search_field_popup_controls_filter_results_and_keep_one_active_field() {
    let mut scene = Fixture::new();
    let select = |scene: &mut Fixture, key| {
        scene.tap(FILTERS);
        scene.frame();
        scene.frame();
        assert!(scene.has_key(key), "the field popup never mounted {key}");
        scene.tap(key);
        scene.frame();
        assert!(
            !scene.has_key(key),
            "the field popup did not dismiss after {key}"
        );
    };
    scene.search.set_query("awesome");
    scene.frame();
    assert!(scene.shows("My Awesome Widget"));
    select(&mut scene, "preview.search.field.name");
    assert!(!scene.shows("My Awesome Widget"));
    assert!(!scene.search.field_enabled(Field::Name));
    select(&mut scene, "preview.search.field.group");
    select(&mut scene, "preview.search.field.package");
    assert!(scene.notices.borrow().is_empty());
    select(&mut scene, "preview.search.field.script");
    assert!(scene.search.field_enabled(Field::Script));
    assert_eq!(
        scene.notices.borrow().as_slice(),
        ["At least one search field must remain enabled."]
    );
    select(&mut scene, "preview.search.field.name");
    assert!(scene.shows("My Awesome Widget"));
}

#[test]
fn empty_and_populated_search_geometry_preserves_editor_at_narrow_toolbar_widths() {
    use incular_core::Rect;
    for width in [250., 300., 350., 400., 520., 560.] {
        let mut scene = Fixture::new();
        let frame = |scene: &mut Fixture| {
            scene
                .runtime
                .run_frame(Constraints::tight(Size::new(width, 140.)))
                .unwrap();
        };
        let bounds = |scene: &Fixture, key: &str| -> Rect {
            let tree = scene.runtime.tree();
            let id = tree.element_with_key(&key.into()).unwrap();
            let rect = tree.element_bounds(id).unwrap();
            assert!(rect.origin.x >= 0. && rect.origin.x + rect.size.width <= width + 0.001);
            assert!(rect.size.width > 0. && rect.size.height > 0.);
            rect
        };
        frame(&mut scene);
        let search_field = bounds(&scene, "preview.search.field");
        let filter_button = bounds(&scene, FILTERS);
        assert!(search_field.size.width >= 80.);
        assert!(!search_field.intersects(filter_button));
        let editor = scene.runtime.tree().element_with_key(&EDITOR.into());
        let icon = bounds(&scene, "preview.search.icon");
        scene.tap(EDITOR);
        let _ = scene
            .runtime
            .handle_input(InputEvent::Text("test query".to_owned()));
        frame(&mut scene);
        assert_eq!(scene.search.query(), "test query");
        assert_eq!(
            scene.runtime.tree().element_with_key(&EDITOR.into()),
            editor
        );
        assert!(scene.focus.has_focus());
        let clear = bounds(&scene, CLEAR);
        assert!(!icon.intersects(clear));
        assert!(!icon.intersects(filter_button));
        assert!(!clear.intersects(filter_button));
        scene.tap(CLEAR);
        frame(&mut scene);
        assert_eq!(scene.search.query(), "");
        assert!(scene.focus.has_focus());
        assert!(!scene.has_key(CLEAR));
    }
}

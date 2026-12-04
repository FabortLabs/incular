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

#[test]
fn empty_preview_toolbar_stays_usable_and_keeps_search_focus_at_every_reference_width() {
    use std::cell::Cell;

    use incular_controls::widget_previews::{PreviewLayout, PreviewToolbar};
    use incular_core::{Rect, ValueNotifier};
    use incular_widgets::widget_previews::{
        PreviewGallery,
        file_filter::{PreviewFileFilter, PreviewPathStyle},
    };

    let search = PreviewSearch::default();
    let focus = FocusNode::new();
    let picker = PreviewSearchControls::new(search.clone()).focus_node(focus.clone());
    let layout = ValueNotifier::new(PreviewLayout::default());
    let inspector = ValueNotifier::new(false);
    let restart_count = Rc::new(Cell::new(0));
    let filter = PreviewFileFilter::<()>::new(PreviewPathStyle::Posix, true, Some(true), []);
    let preference_writes = Rc::new(RefCell::new(Vec::new()));
    let toolbar = PreviewToolbar::new(picker, layout.clone(), inspector.clone(), {
        let restart_count = restart_count.clone();
        move || restart_count.set(restart_count.get() + 1)
    })
    .file_filter(
        filter.clone(),
        {
            let writes = preference_writes.clone();
            move |key, value| {
                writes.borrow_mut().push((key, value));
                Ok::<_, ()>(())
            }
        },
        |()| panic!("the in-memory preference store always accepts writes"),
    );
    let root = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(PreviewGallery::new(
                [],
                "https://docs.flutter.dev/tools/widget-previewer",
            )),
            toolbar.into(),
        ]),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let fit = |runtime: &Runtime, width, keys: &[&str]| {
        let mut rectangles = Vec::<Rect>::new();
        for key in keys {
            let id = runtime
                .tree()
                .element_with_key(&(*key).into())
                .unwrap_or_else(|| panic!("did not mount {key} at width {width}"));
            let rect = runtime.tree().element_bounds(id).unwrap();
            assert!(rect.size.width > 0. && rect.size.height > 0.);
            assert!(
                rect.origin.x >= 0. && rect.origin.x + rect.size.width <= width,
                "{key} exceeds the window at {width}: {rect:?}"
            );
            assert!(rect.origin.y >= 0. && rect.origin.y + rect.size.height <= 800.);
            assert!(
                rectangles.iter().all(|other| !other.intersects(rect)),
                "{key} overlaps another toolbar control at width {width}"
            );
            rectangles.push(rect);
        }
        rectangles
    };
    let frame = |runtime: &mut Runtime, width| {
        runtime
            .run_frame(Constraints::tight(Size::new(width, 800.)))
            .unwrap();
    };
    let tap = |runtime: &mut Runtime, key: &str| {
        let id = runtime.tree().element_with_key(&key.into()).unwrap();
        let rect = runtime.tree().element_bounds(id).unwrap();
        let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer { position, phase });
        }
    };

    frame(&mut runtime, 250.);
    tap(&mut runtime, EDITOR);
    let editor = runtime.tree().element_with_key(&EDITOR.into()).unwrap();
    assert!(focus.has_focus());
    for width in [250., 300., 350., 400., 520., 560., 250.] {
        frame(&mut runtime, width);
        fit(
            &runtime,
            width,
            &[
                "preview.layout.selector",
                "preview.filter.selected-file",
                "preview.search.controls",
                "preview.inspector.toggle",
                "preview.restart.host",
            ],
        );
        assert!(
            fit(&runtime, width, &["preview.search.field", FILTERS])[0]
                .size
                .width
                >= 80.
        );
        assert_eq!(
            runtime.tree().element_with_key(&EDITOR.into()),
            Some(editor)
        );
        assert!(focus.has_focus(), "search focus dropped at width {width}");
        let _ = runtime.handle_input(InputEvent::Text("test query".to_owned()));
        frame(&mut runtime, width);
        assert_eq!(search.query(), "test query");
        fit(&runtime, width, &["preview.search.icon", CLEAR, FILTERS]);
        tap(&mut runtime, CLEAR);
        frame(&mut runtime, width);
        assert!(search.query().is_empty());
    }
    filter.set_editor_available(false);
    frame(&mut runtime, 250.);
    assert!(
        runtime
            .tree()
            .element_with_key(&"preview.filter.selected-file".into())
            .is_none()
    );
    assert!(focus.has_focus());
    assert_eq!(
        runtime.tree().element_with_key(&EDITOR.into()),
        Some(editor)
    );

    filter.set_editor_available(true);
    frame(&mut runtime, 250.);
    tap(&mut runtime, "preview.filter.selected-file");
    assert_eq!(
        preference_writes.borrow().as_slice(),
        [("filterBySelectedFile", false)]
    );
    tap(&mut runtime, "preview.layout.list");
    assert_eq!(layout.value(), PreviewLayout::List);
    tap(&mut runtime, "preview.inspector.toggle");
    assert!(inspector.value());
    tap(&mut runtime, "preview.restart.host");
    assert_eq!(restart_count.get(), 1);
}

#[test]
fn filtering_an_earlier_gallery_entry_does_not_remount_the_focused_preview() {
    use incular_widgets::{
        EditableText, TextEditingController, TextEditingValue,
        widget_previews::{PreviewBuilder, PreviewGallery, PreviewGalleryEntry},
    };

    const RETAINED: &str = "preview-retained-editable";
    let search = PreviewSearch::default();
    let focus = FocusNode::new();
    let editor = TextEditingController::new();
    editor.set_value(TextEditingValue::new("draft"));
    let entry = |name: &str, child| {
        let mut preview = PreviewBuilder::new();
        preview.name = Some(name.to_owned());
        PreviewGalleryEntry::new(preview.build(), child)
    };
    let entries = [
        entry("another", Text::new("Earlier preview").into()),
        entry(
            "editable",
            Widget::from(EditableText::new(editor.clone()).focus_node(focus.clone()))
                .with_key(RETAINED),
        ),
    ];
    let gallery = Builder::new({
        let search = search.clone();
        move |_| {
            let matcher = search.matcher();
            PreviewGallery::new_keyed(
                entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| {
                        matcher.matches(entry.preview.group(), entry.preview.name(), "", "")
                    })
                    .map(|(index, entry)| (index as u64, entry.clone())),
                "https://example.invalid",
            )
            .into()
        }
    });
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, gallery).into()).unwrap();
    let bounds = Constraints::tight(Size::new(400., 300.));
    runtime.run_frame(bounds).unwrap();
    let element = runtime.tree().element_with_key(&RETAINED.into()).unwrap();
    focus.request_focus();
    runtime.run_frame(bounds).unwrap();
    assert!(focus.has_focus());

    // Establish a caret after focusing: some platforms select the draft on focus.
    let caret = TextSelection::collapsed(5);
    editor.set_selection(caret);
    search.set_query("editable");
    runtime.run_frame(bounds).unwrap();
    assert_eq!(
        runtime.tree().element_with_key(&RETAINED.into()),
        Some(element)
    );
    assert!(focus.has_focus());
    assert_eq!(editor.text(), "draft");

    search.clear();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(
        runtime.tree().element_with_key(&RETAINED.into()),
        Some(element)
    );
    assert!(focus.has_focus());
    assert_eq!(editor.selection(), caret);
    let _ = runtime.handle_input(InputEvent::Text("!".to_owned()));
    assert_eq!(editor.text(), "draft!");
}

#[test]
fn preview_viewport_below_search_toolbar_routes_wheel_to_tall_gallery() {
    use incular_widgets::{
        ConstrainedBox, Expanded, LayoutBuilder, ScrollController, SingleChildScrollView, SizedBox,
        widget_previews::{PreviewBuilder, PreviewGallery, PreviewGalleryEntry},
    };
    let scroll = ScrollController::new();
    let controller = scroll.clone();
    let viewport = Builder::new(move |_| {
        let gallery = PreviewGallery::new(
            [PreviewGalleryEntry::new(
                PreviewBuilder::new().build(),
                SizedBox::new().height(920.),
            )],
            "https://example.invalid",
        );
        let controller = controller.clone();
        LayoutBuilder::new(move |_, bounds| {
            let content = ConstrainedBox::new(
                Constraints::new(
                    bounds.max_width(),
                    bounds.max_width(),
                    bounds.min_height(),
                    f32::INFINITY,
                ),
                gallery.clone(),
            );
            SingleChildScrollView::new(content)
                .controller(controller.clone())
                .into()
        })
        .into()
    });
    let root = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(SizedBox::new().height(32.)),
            Expanded::new(viewport).into(),
        ]),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(scroll.viewport_extent(), 568.);
    assert!(
        scroll.max_offset() >= 352.,
        "gallery content was clipped before scrolling"
    );
    let _ = runtime.handle_input(InputEvent::ScrollAt {
        position: Offset::new(400., 300.),
        delta: Offset::new(0., 1200.),
    });
    runtime.run_frame(bounds).unwrap();
    assert_eq!(scroll.offset(), scroll.max_offset());
}

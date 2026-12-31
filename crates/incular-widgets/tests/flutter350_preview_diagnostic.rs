use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PointerPhase, Size, ValueNotifier, time::Instant};
use incular_gestures::PointerEvent;
use incular_semantics::Role;
use incular_widgets::{
    Directionality, Text,
    internal::WidgetTree,
    widget_previews::{
        Preview, PreviewBuilder, PreviewDiagnostic, PreviewDiagnosticFrame, PreviewGallery,
        PreviewGalleryEntry, PreviewSourceLocation,
    },
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
}

fn node(tree: &WidgetTree, label: &str) -> (Role, Offset, Option<String>) {
    let (_, node) = tree
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("{label}: {}", tree.semantics_debug_dump()));
    (
        node.role,
        node.bounds.origin + Offset::new(2., 2.),
        node.state.link_url.clone(),
    )
}

fn tap(tree: &mut WidgetTree, point: Offset, pointer: u64) {
    let time = Instant::now();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        tree.dispatch_gesture(PointerEvent {
            pointer,
            position: point,
            phase,
            time,
        });
    }
}

#[test]
fn failed_factory_keeps_preview_name_and_only_live_editor_links_open_sources() {
    const FILE: &str = "test/error_widget_test.dart 46:23";
    const SDK: &str = "dart:async 12:1";
    const PACKAGE: &str = "package:gallery/src/host.dart 13:5";
    const UNPARSED: &str = "<anonymous>";
    let file = PreviewSourceLocation {
        uri: "file:///preview/test/error_widget_test.dart".into(),
        line: Some(46),
        column: Some(23),
    };
    let package = PreviewSourceLocation {
        uri: "package:gallery/src/host.dart".into(),
        line: Some(13),
        column: Some(5),
    };
    let editor = ValueNotifier::new(true);
    let navigation = Rc::new(RefCell::new(Vec::new()));
    let diagnostic = PreviewDiagnostic::new(
        "Error!",
        [
            PreviewDiagnosticFrame {
                text: FILE.into(),
                source: Some(file.clone()),
            },
            PreviewDiagnosticFrame {
                text: SDK.into(),
                source: Some(PreviewSourceLocation {
                    uri: "dart:async".into(),
                    line: Some(12),
                    column: Some(1),
                }),
            },
            PreviewDiagnosticFrame {
                text: PACKAGE.into(),
                source: Some(package.clone()),
            },
            PreviewDiagnosticFrame {
                text: UNPARSED.into(),
                source: None,
            },
        ],
        180.,
    )
    .editor(editor.clone(), {
        let navigation = navigation.clone();
        move |location| navigation.borrow_mut().push(location.clone())
    });

    let mut preview = PreviewBuilder::new();
    preview.name = Some("Broken preview".into());
    let failed = PreviewDiagnostic::build_preview(move || Err(diagnostic.clone()));
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            PreviewGallery::new(
                [
                    PreviewGalleryEntry::new(preview.build(), failed),
                    PreviewGalleryEntry::new(Preview::default(), Text::new("Healthy preview")),
                ],
                "https://flutter.dev/to/widget-previews",
            ),
        )
        .into(),
    )
    .unwrap();
    layout(&mut tree);
    for title in [
        "Failed to initialize widget tree: Error!",
        "Broken preview",
        "Healthy preview",
        "Stacktrace:",
        UNPARSED,
    ] {
        assert_ne!(node(&tree, title).0, Role::Link);
    }

    let (role, file_point, link) = node(&tree, FILE);
    assert_eq!(role, Role::Link);
    assert_eq!(link, Some(file.uri.clone()));
    let (role, sdk_point, link) = node(&tree, SDK);
    assert_ne!(role, Role::Link);
    assert_eq!(link, None);
    let (role, package_point, link) = node(&tree, PACKAGE);
    assert_eq!(role, Role::Link);
    assert_eq!(link, Some(package.uri.clone()));
    for (pointer, point) in [file_point, sdk_point, package_point]
        .into_iter()
        .enumerate()
    {
        tap(&mut tree, point, pointer as u64 + 1);
    }
    assert_eq!(*navigation.borrow(), [file.clone(), package]);

    // Toggling availability disables even a tap before its rebuild is drawn.
    assert!(editor.set_value(false));
    tap(&mut tree, file_point, 4);
    assert_eq!(navigation.borrow().len(), 2);
    layout(&mut tree);
    for (pointer, label) in [FILE, SDK, PACKAGE, UNPARSED].into_iter().enumerate() {
        let (role, point, link) = node(&tree, label);
        assert_ne!(role, Role::Link);
        assert_eq!(link, None);
        tap(&mut tree, point, pointer as u64 + 5);
    }
    assert_eq!(navigation.borrow().len(), 2);

    assert!(editor.set_value(true));
    layout(&mut tree);
    let (role, point, link) = node(&tree, FILE);
    assert_eq!(role, Role::Link);
    assert_eq!(link, Some(file.uri.clone()));
    tap(&mut tree, point, 9);
    assert_eq!(navigation.borrow().last(), Some(&file));
}

fn labels_containing(tree: &WidgetTree, text: &str) -> usize {
    tree.semantics()
        .iter()
        .filter(|(_, node)| {
            node.label
                .as_deref()
                .is_some_and(|label| label.contains(text))
        })
        .count()
}

fn gallery_with_preview(
    title: &str,
    child: impl Into<incular_widgets::Widget>,
) -> incular_widgets::Widget {
    let mut preview = PreviewBuilder::new();
    preview.name = Some(title.into());
    Directionality::new(
        TextDirection::Ltr,
        PreviewGallery::new(
            [
                PreviewGalleryEntry::new(preview.build(), child),
                PreviewGalleryEntry::new(Preview::default(), Text::new("Healthy preview")),
            ],
            "https://flutter.dev/to/widget-previews",
        ),
    )
    .into()
}

#[test]
fn unconstrained_preview_reports_first_and_cannot_hit_an_unlaid_subtree() {
    use incular_widgets::{GestureDetector, HitTestBehavior, SizedBox, Widget};
    let hit_count = Rc::new(std::cell::Cell::new(0));
    let bad: Widget = SizedBox::expand().child(Text::new("Unlaid preview")).into();
    let bad = GestureDetector::new(bad)
        .behavior(HitTestBehavior::Opaque)
        .on_tap({
            let hit_count = hit_count.clone();
            move || hit_count.set(hit_count.get() + 1)
        });
    let mut tree = WidgetTree::new();
    tree.mount(gallery_with_preview("Unbounded", bad)).unwrap();
    layout(&mut tree);
    let errors = tree.take_preview_layout_errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].unconstrained);
    assert!(
        errors[0]
            .to_string()
            .contains("A widget preview was rendered with unconstrained dimensions.")
    );
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 0);
    assert_eq!(labels_containing(&tree, "Unlaid preview"), 0);
    let (_, title_at, _) = node(&tree, "Unbounded");
    tap(
        &mut tree,
        Offset::new(title_at.x + 20., title_at.y + 100.),
        19,
    );
    assert_eq!(hit_count.get(), 0);
    assert!(tree.take_preview_layout_errors().is_empty());
    let _ = tree.paint();
    layout(&mut tree);
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 1);
    assert!(tree.take_preview_layout_errors().is_empty());
    assert_eq!(labels_containing(&tree, "Healthy preview"), 1);
}

#[test]
fn preview_editable_in_row_recovers_after_reassembly_of_same_descriptor() {
    use incular_widgets::{Builder, EditableText, FocusNode, Row, SizedBox, TextEditingController};
    let fixed = Rc::new(std::cell::Cell::new(false));
    let editor_focus = FocusNode::new();
    let preview = Builder::new({
        let fixed = fixed.clone();
        let editor_focus = editor_focus.clone();
        let controller = TextEditingController::with_text("Recovered editor");
        move |_| {
            let editor = EditableText::new(controller.clone()).focus_node(editor_focus.clone());
            if fixed.get() {
                SizedBox::new().width(200.).child(editor).into()
            } else {
                Row::new([editor]).into()
            }
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(gallery_with_preview("Editor", preview)).unwrap();
    layout(&mut tree);
    let errors = tree.take_preview_layout_errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].original.contains("it fills its width"));
    layout(&mut tree);
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 1);
    assert!(
        tree.focusable_elements()
            .iter()
            .all(|&id| tree.focus_node_at(id).as_ref() != Some(&editor_focus))
    );
    fixed.set(true);
    tree.retry_failed_preview_layouts();
    layout(&mut tree);
    assert!(tree.take_preview_layout_errors().is_empty());
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 0);
    assert!(
        tree.focusable_elements()
            .iter()
            .any(|&id| tree.focus_node_at(id).as_ref() == Some(&editor_focus))
    );
    assert_eq!(labels_containing(&tree, "Healthy preview"), 1);
}

#[test]
fn custom_preview_layout_error_keeps_its_original_message() {
    use incular_widgets::{CustomSingleChildLayout, SingleChildLayoutDelegate, SizedBox};
    struct Throws;
    impl SingleChildLayoutDelegate for Throws {
        fn get_size(&self, _: Constraints) -> Size {
            panic!("Bad state: custom layout failure");
        }
        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }
    let mut tree = WidgetTree::new();
    let bad = CustomSingleChildLayout::new(Throws, SizedBox::shrink());
    tree.mount(gallery_with_preview("Custom layout", bad))
        .unwrap();
    layout(&mut tree);
    let errors = tree.take_preview_layout_errors();
    assert_eq!(errors.len(), 1);
    assert!(!errors[0].unconstrained);
    assert_eq!(errors[0].to_string(), "Bad state: custom layout failure");
    assert_eq!(labels_containing(&tree, "custom layout failure"), 0);
    layout(&mut tree);
    assert_eq!(
        labels_containing(&tree, "Bad state: custom layout failure"),
        1
    );
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 0);
    assert_eq!(labels_containing(&tree, "Healthy preview"), 1);
}

#[test]
fn infinite_custom_paint_preserves_its_header_and_a_finite_preview_still_renders() {
    use incular_widgets::{CustomPaint, Row};
    let paint = || CustomPaint::new(Size::ZERO, Default::default()).fill_to_constraints();
    let mut tree = WidgetTree::new();
    let bad = Row::new([paint()]);
    tree.mount(gallery_with_preview("InfiniteCustomPaintPreview", bad))
        .unwrap();
    layout(&mut tree);
    let errors = tree.take_preview_layout_errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].original.starts_with("CustomPaint at "));
    layout(&mut tree);
    assert!(tree.take_preview_layout_errors().is_empty());
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 1);
    assert_eq!(labels_containing(&tree, "InfiniteCustomPaintPreview"), 1);
    assert_eq!(labels_containing(&tree, "Healthy preview"), 1);

    let mut finite = PreviewBuilder::new();
    finite.size = Some(Size::new(120., 60.));
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            PreviewGallery::new(
                [PreviewGalleryEntry::new(finite.build(), paint())],
                "https://flutter.dev",
            ),
        )
        .into(),
    )
    .unwrap();
    layout(&mut tree);
    assert!(tree.take_preview_layout_errors().is_empty());
    assert_eq!(labels_containing(&tree, "unconstrained dimensions"), 0);
}

#[test]
#[cfg(panic = "unwind")]
fn a_nested_ordinary_preview_builder_keeps_generic_recovery_and_the_neighbor() {
    use incular_core::FlutterError;
    use incular_rendering::PaintCommand;
    use incular_widgets::{Builder, SizedBox};
    let diagnostics = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let diagnostics = diagnostics.clone();
            move |error| {
                diagnostics
                    .borrow_mut()
                    .push(error.summary().as_str().to_owned())
            }
        },
        || {
            let mut tree = WidgetTree::new();
            let bad = SizedBox::new()
                .width(160.)
                .height(60.)
                .child(Builder::new(|_| panic!("Bad state: nested build failure")));
            tree.mount(gallery_with_preview("Broken preview", bad))
                .unwrap();
            layout(&mut tree);
            assert!(tree.take_preview_layout_errors().is_empty());
            assert_eq!(*diagnostics.borrow(), ["Bad state: nested build failure"]);
            assert_eq!(labels_containing(&tree, "Broken preview"), 1);
            assert_eq!(labels_containing(&tree, "Healthy preview"), 1);
            let fallback = if cfg!(debug_assertions) {
                0xf0900000
            } else {
                0xf0c0c0c0
            };
            assert!(
                tree.paint()
                    .expanded()
                    .commands()
                    .iter()
                    .any(|command| matches!(
                        command, PaintCommand::Rect { color, .. } if color.to_argb32() == fallback
                    ))
            );
        },
    );
}

#[test]
#[cfg(panic = "unwind")]
fn a_nested_constraint_builder_reports_a_preview_layout_error_and_can_retry() {
    use incular_widgets::{LayoutBuilder, SizedBox};
    let fixed = Rc::new(std::cell::Cell::new(false));
    let dynamic = LayoutBuilder::new({
        let fixed = fixed.clone();
        move |_, _| {
            assert!(fixed.get(), "Bad state: nested layout builder failure");
            Text::new("Recovered layout builder").into()
        }
    });
    let mut tree = WidgetTree::new();
    let bad = SizedBox::new().width(160.).height(60.).child(dynamic);
    tree.mount(gallery_with_preview("Broken preview", bad))
        .unwrap();
    layout(&mut tree);
    let errors = tree.take_preview_layout_errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].to_string(),
        "Bad state: nested layout builder failure"
    );
    assert!(!errors[0].unconstrained);
    layout(&mut tree);
    assert_eq!(labels_containing(&tree, "nested layout builder failure"), 1);
    assert_eq!(labels_containing(&tree, "Broken preview"), 1);
    assert_eq!(labels_containing(&tree, "Healthy preview"), 1);

    fixed.set(true);
    tree.retry_failed_preview_layouts();
    layout(&mut tree);
    assert!(tree.take_preview_layout_errors().is_empty());
    assert_eq!(labels_containing(&tree, "nested layout builder failure"), 0);
    assert_eq!(labels_containing(&tree, "Recovered layout builder"), 1);
}

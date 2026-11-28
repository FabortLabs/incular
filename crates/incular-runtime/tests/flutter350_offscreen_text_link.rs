use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_semantics::{Role, SemanticAction, SemanticActionKind};
use incular_text::{TextSpan, TextSpanGesture, TextSpanGestureKind, TextStyle};
use incular_widgets::{SingleChildScrollView, Text};

#[test]
fn offscreen_text_link_is_hidden_and_can_scroll_its_own_range_into_view() {
    const ON: &str = "onscreen\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n";
    const OFF: &str = "off screen";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    incular_text::register_application_font_as(
        "FlutterTest offscreen link",
        std::fs::read(font).unwrap(),
    );
    let span = TextSpan::new(ON)
        .style(
            TextStyle::default()
                .font_family("FlutterTest offscreen link")
                .font_size(200.),
        )
        .child(
            TextSpan::new(OFF).recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {})),
        );
    let controller = ScrollController::new();
    let scroll = SingleChildScrollView::new(Text::rich(span).text_direction(TextDirection::Ltr))
        .controller(controller.clone());
    let mut runtime = Runtime::new(scroll.into()).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(viewport).unwrap();
    let graph = runtime.tree().semantics();
    let (scroll_id, scroll) = graph
        .iter()
        .find(|(_, node)| node.role == Role::ScrollView)
        .unwrap();
    assert!(scroll.state.has_implicit_scrolling);
    assert!(scroll.supports_action(SemanticActionKind::ScrollUp));
    assert!(scroll.supports_action(SemanticActionKind::ScrollToOffset));
    assert_eq!(graph.roots(), [scroll_id]);
    let (link, node) = graph
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(OFF))
        .unwrap();
    assert_eq!(node.role, Role::Link);
    assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
    assert!(node.state.hidden);
    assert!(node.supports_action(SemanticActionKind::Activate));
    assert!(node.supports_action(SemanticActionKind::ShowOnScreen));
    assert!(
        graph
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(ON) && !node.state.hidden)
    );
    assert_eq!(controller.offset(), 0.);
    assert!(runtime.dispatch_semantic_action(link, SemanticAction::ShowOnScreen));
    runtime.run_frame(viewport).unwrap();
    assert!(controller.offset() > 0.);
    let transformed = runtime.tree().semantics().node(link).unwrap();
    assert!(!transformed.state.hidden, "{:?}", transformed.bounds);
}

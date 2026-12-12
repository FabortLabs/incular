use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::{Role, SemanticAnnotationFlag};
use incular_widgets::{Placeholder, Semantics, internal::WidgetTree};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn observation() -> String {
    let mut tree = WidgetTree::new();
    let header = Semantics::new(Placeholder::new()).header(true);
    tree.mount(Semantics::new(header).role(Role::Dialog).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    tree.update_semantics();
    let semantics = tree.semantics();
    let root = semantics.node(semantics.root().unwrap()).unwrap();
    assert_eq!(root.role, Role::Dialog);
    assert_ne!(
        root.state
            .annotation_flags
            .get(SemanticAnnotationFlag::Header),
        Some(true)
    );
    let [id] = root.children.as_slice() else {
        panic!("a browser header should have an independent semantic node");
    };
    let header = semantics.node(*id).unwrap();
    assert_eq!(header.role, Role::Heading);
    assert_eq!(
        header
            .state
            .annotation_flags
            .get(SemanticAnnotationFlag::Header),
        Some(true)
    );
    "dialog and heading have separate semantic nodes".into()
}

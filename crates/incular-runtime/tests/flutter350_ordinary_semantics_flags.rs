use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_semantics::{CheckedState, SemanticAnnotationFlag as Flag};
use incular_widgets::{Semantics, SizedBox, Widget};

const BOUNDS: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(variant: u8) -> Widget {
    let base = Semantics::new(SizedBox::expand());
    match variant {
        0 | 3 => base
            .container(true)
            .explicit_child_nodes(true)
            .enabled(true)
            .hidden(true)
            .checked(if variant == 0 {
                CheckedState::Checked
            } else {
                CheckedState::Indeterminate
            })
            .selected(true)
            .button(true)
            .slider(true)
            .keyboard_key(true)
            .link(true)
            .text_field(true)
            .read_only(true)
            .focused(true)
            .focusable(true)
            .in_mutually_exclusive_group(true)
            .header(true)
            .obscured(true)
            .multiline(true)
            .scopes_route(true)
            .names_route(true)
            .image(true)
            .live_region(true)
            .expanded(true)
            .required(true),
        1 => base.container(true).scopes_route(false),
        _ => base.toggled(true),
    }
    .into()
}

#[test]
fn regular_semantics_matches_all_four_pinned_flag_snapshots() {
    // The explicit-child annotation sometimes needs a proxy around its child.
    // Update through a stable parent instead of directly replacing that proxy.
    let view = |variant| SizedBox::expand().child(scene(variant)).into();
    let mut runtime = Runtime::new(view(0)).unwrap();
    runtime.run_frame(Constraints::tight(BOUNDS)).unwrap();
    let root = runtime.tree().root().unwrap();
    let flags = [
        Flag::Button,
        Flag::Slider,
        Flag::KeyboardKey,
        Flag::Link,
        Flag::TextField,
        Flag::MutuallyExclusiveGroup,
        Flag::Header,
        Flag::ScopesRoute,
        Flag::NamesRoute,
        Flag::Image,
    ];
    for variant in 0..4 {
        runtime.schedule_update(root, view(variant)).unwrap();
        runtime.run_frame(Constraints::tight(BOUNDS)).unwrap();
        let tree = runtime.tree().semantics();
        let semantic = tree.node(tree.root().unwrap()).unwrap();
        assert_eq!(tree.iter().count(), 1);
        assert!(semantic.children.is_empty() && semantic.actions.is_empty());
        assert_eq!(
            semantic.bounds,
            Rect::from_origin_size(Offset::ZERO, BOUNDS)
        );
        let state = &semantic.state;
        if variant == 0 || variant == 3 {
            let checked = if variant == 0 {
                CheckedState::Checked
            } else {
                CheckedState::Indeterminate
            };
            assert_eq!(state.checked, Some(checked));
            assert_eq!(state.toggled, None);
            assert!(state.enabled && state.has_enabled_state);
            assert!(state.hidden && state.selected && state.focusable && state.focused);
            assert!(state.read_only && state.obscured && state.multiline);
            assert!(state.live_region && state.required);
            assert_eq!(state.expanded, Some(true));
            for flag in flags {
                assert_eq!(state.annotation_flags.get(flag), Some(true), "{flag:?}");
            }
        } else {
            assert_eq!(state.checked, None);
            assert_eq!(state.toggled, if variant == 2 { Some(true) } else { None });
            assert_eq!(state.expanded, None);
            assert!(
                !state.required
                    && !state.hidden
                    && !state.selected
                    && !state.focusable
                    && !state.focused
            );
            assert!(
                !state.has_enabled_state
                    && !state.read_only
                    && !state.obscured
                    && !state.multiline
                    && !state.live_region
            );
            for flag in flags {
                assert_ne!(state.annotation_flags.get(flag), Some(true), "{flag:?}");
            }
        }
    }
    assert!(runtime.focused_element().is_none());
}

#[test]
fn required_state_distinguishes_absent_true_and_false_on_the_same_node() {
    use incular_runtime::flutter_semantics_data_json;
    use serde_json::json;

    let scene = |required: Option<bool>| -> Widget {
        let field = Semantics::new(SizedBox::expand())
            .container(true)
            .label("Field");
        let field = match required {
            Some(required) => field.required(required),
            None => field,
        };
        SizedBox::expand().child(field).into()
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut original = None;
    for required in [None, Some(true), Some(false), None] {
        runtime.schedule_update(root, scene(required)).unwrap();
        runtime.run_frame(Constraints::tight(BOUNDS)).unwrap();
        let graph = runtime.tree().semantics();
        let id = graph.root().unwrap();
        assert_eq!(id, *original.get_or_insert(id));
        let node = graph.node(id).unwrap();
        assert_eq!(node.state.required_state(), required);
        assert_eq!(node.state.required, required == Some(true));
        assert_eq!(
            flutter_semantics_data_json(node)["flags"],
            match required {
                Some(true) => json!(["hasRequiredState", "isRequired"]),
                Some(false) => json!(["hasRequiredState"]),
                None => json!([]),
            }
        );
    }
}

#[test]
fn implicit_and_forced_merges_preserve_an_explicitly_optional_label() {
    use incular_config::TextDirection;
    use incular_runtime::flutter_semantics_data_json;
    use incular_widgets::{Column, Directionality, MergeSemantics};
    use serde_json::json;

    for force in [false, true] {
        let children = Column::new([
            Semantics::new(SizedBox::square(20.))
                .label("Optional")
                .required(false),
            Semantics::new(SizedBox::square(20.))
                .label("Off")
                .toggled(false),
        ]);
        let wrapper: Widget = if force {
            MergeSemantics::new(children).into()
        } else {
            Semantics::new(children).container(true).into()
        };
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, wrapper).into()).unwrap();
        runtime.run_frame(Constraints::tight(BOUNDS)).unwrap();
        let tree = runtime.tree().semantics();
        let node = tree.node(tree.root().unwrap()).unwrap();
        assert_eq!(node.label.as_deref(), Some("Optional\nOff"));
        assert!(node.children.is_empty());
        assert_eq!(node.state.required_state(), Some(false));
        assert_eq!(node.state.toggled, Some(false));
        assert_eq!(
            flutter_semantics_data_json(node)["flags"],
            json!(["hasToggledState", "hasRequiredState"])
        );
    }
}

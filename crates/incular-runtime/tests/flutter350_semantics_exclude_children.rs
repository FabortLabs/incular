use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNodeId};
use incular_widgets::{
    Center, Directionality, GestureDetector, HitTestBehavior, RawPointerEvent, Semantics, SizedBox,
    Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
}

#[test]
fn semantics_exclude_children_keeps_only_the_parent_label_and_direction() {
    let root = Semantics::new(
        Semantics::new(SizedBox::shrink())
            .label("other label")
            .text_direction(TextDirection::Ltr),
    )
    .label("label")
    .text_direction(TextDirection::Ltr)
    .exclude_semantics(true);
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let [root] = tree.roots() else {
        panic!("expected one retained semantic node")
    };
    let root = tree.node(*root).unwrap();
    assert_eq!(tree.iter().count(), 1);
    assert_eq!(root.label.as_deref(), Some("label"));
    assert_eq!(root.state.text_direction, Some(TextDirection::Ltr));
    assert!(root.children.is_empty());
    assert!(root.actions.is_empty());
}

fn tap(runtime: &mut Runtime) {
    let at = Offset::new(400., 300.);
    let time = Instant::now();
    for (elapsed, phase, buttons) in [
        (0, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (20, PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            buttons,
            at,
            phase,
            time + Duration::from_millis(elapsed),
        ));
    }
}

#[test]
fn explicit_exclusion_toggles_keep_the_parent_id_and_preserve_real_pointer_input() {
    let taps = Rc::new(Cell::new(0));
    let scene = |exclude| -> Widget {
        let pointer_taps = Rc::clone(&taps);
        let semantic_taps = Rc::clone(&taps);
        let pointer = GestureDetector::new(SizedBox::square(100.))
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true)
            .on_tap(move || pointer_taps.set(pointer_taps.get() + 1));
        let descendant = Semantics::new(Widget::from(pointer).with_key("pointer"))
            .label("other label")
            .container(true)
            .on_tap(move || semantic_taps.set(semantic_taps.get() + 1));
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                Semantics::new(descendant)
                    .label("label")
                    .exclude_semantics(exclude),
            ),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let widget_root = runtime.tree().root().unwrap();
    let parent = runtime.tree().semantics().root().unwrap();
    let pointer = runtime.tree().element_with_key(&"pointer".into()).unwrap();
    let mut last_visible: Option<SemanticNodeId> = None;

    for (step, exclude) in [false, true, false].into_iter().enumerate() {
        if step > 0 {
            runtime
                .schedule_update(widget_root, scene(exclude))
                .unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), [parent]);
        let root = tree.node(parent).unwrap();
        assert_eq!(root.label.as_deref(), Some("label"));
        assert_eq!(root.children.len(), usize::from(!exclude));
        assert!(root.actions.is_empty());
        if exclude {
            assert_eq!(tree.iter().count(), 1);
            assert!(
                !runtime.dispatch_semantic_action(last_visible.unwrap(), SemanticAction::Activate)
            );
        } else {
            let descendant = tree.node(root.children[0]).unwrap();
            assert_eq!(descendant.label.as_deref(), Some("other label"));
            assert!(descendant.children.is_empty());
            assert_eq!(
                descendant.actions.as_slice(),
                [SemanticActionKind::Activate]
            );
            last_visible = Some(descendant.id);
        }
        assert_eq!(
            runtime.tree().element_with_key(&"pointer".into()),
            Some(pointer)
        );
        tap(&mut runtime);
        assert_eq!(taps.get(), step + 1);
    }
}

use incular::{
    config::Constraints,
    core::Size,
    prelude::{MountedState, UniqueWidget},
    runtime::Runtime,
    widgets::{GlobalKey, SizedBox},
};

#[test]
fn application_prelude_exposes_state_from_the_current_runtime_only() {
    let unique = UniqueWidget::new(
        GlobalKey::new(),
        || 17_u32,
        |value, _| SizedBox::square(*value as f32).into(),
    );
    let mut runtime = Runtime::new(unique.clone().into()).unwrap();
    runtime.run_frame(Constraints::at_most(100., 100.)).unwrap();
    let state: MountedState<u32> = unique.current_state(runtime.tree()).unwrap();
    assert_eq!(*state.value(), 17);
    assert_eq!(runtime.tree().root_layout_size(), Some(Size::new(17., 17.)));
}

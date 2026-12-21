#![cfg(not(any(target_arch = "wasm32", incular_d3d11)))]

use super::*;

#[test]
fn graph_orders_fanout_and_rejects_incompatible_or_stale_aliases() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for graph resources: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let a = gpu.take_effect_temp(9, 11);
    let b = gpu.take_effect_temp(9, 11);
    let c = gpu.take_effect_temp(9, 11);
    let view = a._color.create_view(&Default::default());
    let format = a.format;
    let mut last_input = Some(a);
    let graph = &mut gpu.graph;
    graph.begin();
    graph.write(&view);
    assert!(
        graph
            .alias_after_read(&mut last_input, 9, 11, format)
            .is_none()
    );
    graph.transfer(&view, &b.color_view);
    assert_eq!(graph.predecessor, 1);
    graph.transfer(&view, &c.color_view);
    assert_eq!(graph.predecessor, 1);
    assert!(
        graph
            .alias_after_read(&mut last_input, 11, 9, format)
            .is_none()
    );
    assert!(
        graph
            .alias_after_read(&mut last_input, 9, 11, COVERAGE_FORMAT)
            .is_none()
    );
    let target = graph
        .alias_after_read(&mut last_input, 9, 11, format)
        .unwrap();
    assert!(last_input.is_none());
    graph.transfer(&b.color_view, &target.color_view);
    assert_eq!(
        graph.predecessor, 3,
        "the overwrite waits for the second reader"
    );
    last_input = Some(target);
    assert!(
        graph
            .alias_after_read(&mut last_input, 9, 11, format)
            .is_none()
    );
    graph.submitted();
    assert!(graph.resources.is_empty());
    graph.transfer(&view, &b.color_view);
    assert_eq!(
        graph.predecessor, 0,
        "prior submission is an ordered import"
    );
}

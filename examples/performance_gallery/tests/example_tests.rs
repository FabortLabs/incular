#![allow(dead_code)]

#[path = "../main.rs"]
mod example;
#[test]
fn scenario_contract_is_valid() {
    example::example_support::assert_scenario(example::simulations::SCENARIO);
}

/// The look of a desktop window, for parts mounted without the app.
fn look() -> example::ui::Ui {
    let theme = example::ui::theme(incular::prelude::Brightness::Light);
    example::ui::Ui::of(theme, false)
}

#[test]
fn gallery_sliver_list_receives_a_bounded_nonempty_viewport() {
    use example::{hundred_thousand_widgets, million_variable_list};
    use incular::prelude::*;

    let ui = look();
    let mut tree = incular_widgets::internal::WidgetTree::new();
    tree.mount(ui.app(hundred_thousand_widgets(&ui))).unwrap();
    tree.layout(Constraints::tight(Size::new(760., 640.)))
        .expect("layout");

    let diagnostics = tree.sliver_viewport_diagnostics().unwrap();
    assert_eq!(diagnostics.logical_item_count, 100_000);
    assert!(diagnostics.viewport_extent > 0.);
    // The list fills the space it gets and no more.
    assert!(diagnostics.viewport_extent <= 640.);
    assert!(diagnostics.materialized_item_count > 0);
    assert!(diagnostics.materialized_item_count < 100);

    tree.mount(ui.app(million_variable_list(&ui))).unwrap();
    tree.layout(Constraints::tight(Size::new(760., 640.)))
        .expect("layout");
    let variable = tree.sliver_viewport_diagnostics().unwrap();
    assert_eq!(variable.logical_item_count, 1_000_000);
    assert!(variable.viewport_extent > 0.);
    assert!(variable.materialized_item_count > 0);
    assert!(variable.materialized_item_count < 100);
}

#[test]
fn multi_window_action_is_reachable_after_selecting_workload() {
    use incular::prelude::*;
    use std::{thread, time::Duration};

    let shared = Signal::new(0_u32);
    let shared_for_build = shared.clone();
    let mut application = Application::new(move |cx| {
        let ui = look();
        ui.app(example::multi_window(
            &ui,
            &shared_for_build,
            cx.window_opener()
                .expect("application owns a window opener"),
        ))
    })
    .expect("performance workload should build");
    let simulation = application.simulation();
    let worker = thread::spawn(move || simulation.click("Open sibling window"));

    for _ in 0..2_000 {
        application.process_simulation_requests();
        if worker.is_finished() {
            let result = worker.join().expect("simulation worker should not panic");
            assert!(result.is_ok(), "selector simulation failed: {result:?}");
            let windows = application.active_window_ids();
            assert_eq!(windows.len(), 2);

            let sibling = application.simulation().for_window(windows[1]);
            let sibling_worker = thread::spawn(move || sibling.click("Shared counter: 0"));
            for _ in 0..2_000 {
                application.process_simulation_requests();
                if sibling_worker.is_finished() {
                    let result = sibling_worker
                        .join()
                        .expect("sibling simulation worker should not panic");
                    assert!(result.is_ok(), "sibling simulation failed: {result:?}");
                    assert_eq!(shared.get(), 1);
                    return;
                }
                thread::park_timeout(Duration::from_millis(1));
            }
            panic!("sibling simulation request was not serviced");
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }

    panic!("multi-window simulation request was not serviced");
}

#[test]
fn multi_window_action_is_reachable_after_selector_click() {
    use incular::prelude::*;
    use std::time::Duration;

    use example::{Workloads, navigation, scenario_view};

    let selected = Signal::new(0_usize);
    let workloads = Workloads::new();
    let selected_for_build = selected.clone();
    let navigation_selection = selected_for_build.clone();
    let mut application = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(1440., 900.),
            ..WindowOptions::default()
        },
        move |cx| {
            let ui = look();
            let selected = selected_for_build.get();
            ui.app(Column::new([
                navigation(&ui, selected, &navigation_selection),
                Expanded::new(scenario_view(&ui, selected, &workloads, cx)).into(),
            ]))
        },
    )
    .expect("performance gallery selector should build");
    let simulation = application.simulation();
    let worker = std::thread::spawn(move || {
        simulation
            .click("Multi-window")
            .and_then(|_| simulation.click("Open sibling window"))
    });

    for _ in 0..2_000 {
        application.process_simulation_requests();
        if worker.is_finished() {
            let result = worker.join().expect("simulation worker should not panic");
            assert!(result.is_ok(), "selector simulation failed: {result:?}");
            assert_eq!(application.active_window_ids().len(), 2);
            return;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }

    panic!("selector simulation request was not serviced");
}

#[test]
fn diagnostic_overlay_does_not_block_lower_navigation_tiles() {
    use incular::prelude::*;
    use incular::time::Instant;
    use incular::widgets::internal::performance_overlay_placeholder;
    use std::time::Duration;

    let selected = Signal::new(0_usize);
    let selection_for_build = selected.clone();
    let mut application = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(1440., 900.),
            ..WindowOptions::default()
        },
        move |_| {
            let ui = look();
            ui.app(Stack::new([
                Widget::from(ConstrainedBox::new(
                    Constraints::tight(Size::new(350., 700.)),
                    example::navigation(&ui, 0, &selection_for_build),
                )),
                Positioned::new(performance_overlay_placeholder())
                    .top(500.)
                    .right(44.)
                    .into(),
            ]))
        },
    )
    .expect("performance gallery overlay test should build");
    application.set_profiler_mode(ProfilerMode::Diagnostic);
    let window = application.primary_window();
    application
        .run_window_frame_at(
            window,
            Constraints::tight(Size::new(1440., 900.)),
            Instant::now(),
        )
        .expect("initial performance gallery frame");
    application
        .install_performance_overlay(window)
        .expect("performance overlay should install");

    let simulation = application.simulation();
    let worker = std::thread::spawn(move || simulation.click("Doc edit"));
    for _ in 0..2_000 {
        application.process_simulation_requests();
        if worker.is_finished() {
            let result = worker.join().expect("simulation worker should not panic");
            assert!(result.is_ok(), "lower navigation click failed: {result:?}");
            assert_eq!(selected.get(), 14);
            return;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }

    panic!("lower navigation simulation request was not serviced");
}

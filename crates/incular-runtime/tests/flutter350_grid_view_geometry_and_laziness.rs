//! Behavior probes against the pinned widgets/grid_view_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, time::Instant,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Center, Directionality, GridView, ScrollController, SizedBox, SliverGridDelegate,
    Widget,
};

const MARK: Color = Color::rgba(0, 255, 0, 255);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn tile(index: usize) -> Widget {
    Widget::box_(Size::new(100., 100.), MARK).with_key(index as u64)
}

struct Probe {
    runtime: Runtime,
    now: Instant,
}

impl Probe {
    fn new(child: impl Into<Widget>) -> Self {
        Self {
            runtime: Runtime::new(scene(child)).unwrap(),
            now: Instant::now(),
        }
    }

    fn frame(&mut self) -> DisplayList {
        self.runtime
            .run_frame_at(Constraints::tight(VIEW), self.now)
            .unwrap()
            .0
    }

    fn bounds(&self, id: usize) -> Option<Rect> {
        let tree = self.runtime.tree();
        tree.element_bounds(tree.element_with_key(&(id as u64).into())?)
    }

    fn visible(&self, id: usize) -> bool {
        self.bounds(id)
            .is_some_and(|rect| rect.intersects(Rect::from_origin_size(Offset::ZERO, VIEW)))
    }

    fn drag_y(&mut self, distance: f32, duration: Duration) {
        let start = Offset::new(400., 300.);
        let event = |p: &mut Self, phase, fraction| {
            let _ = p.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 0,
                    kind: PointerDeviceKind::Touch,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::EMPTY,
                    phase,
                    position: start + Offset::new(0., distance * fraction),
                },
                p.now,
            );
        };
        event(self, PointerPhase::Down, 0.);
        for index in 1..=50 {
            self.now += duration / 50;
            event(self, PointerPhase::Move, index as f32 / 50.);
            if index % 5 == 0 {
                self.frame();
            }
        }
        event(self, PointerPhase::Up, 1.);
        self.frame();
    }

    fn settle(&mut self) {
        for _ in 0..300 {
            self.now += Duration::from_millis(16);
            self.frame();
            if !self.runtime.frame_requested() {
                return;
            }
        }
        panic!("grid did not settle");
    }
}

#[test]
fn an_empty_grid_mounts_without_painting_or_scroll_extent() {
    let controller = ScrollController::new();
    let grid = GridView::count(4, [] as [Widget; 0])
        .drag_start_behavior(incular_core::DragStartBehavior::Down)
        .controller(controller.clone());
    let mut p = Probe::new(grid);
    let list = p.frame();
    assert!(
        list.expanded()
            .commands()
            .iter()
            .all(|c| !matches!(c, PaintCommand::Rect { color, .. } if *color == MARK))
    );
    assert_eq!(controller.max_offset(), 0.);
}

#[test]
fn one_line_grid_paints_only_two_children_with_no_cache() {
    let grid = GridView::count(2, (0..4).map(tile)).cache_extent(0.);
    let mut p = Probe::new(Center::new(SizedBox::new().height(200.).child(grid)));
    let list = p.frame();
    let commands = list
        .expanded()
        .commands()
        .iter()
        .filter(|c| {
            matches!(c,
                PaintCommand::Rect { color, .. } if *color == MARK
            )
        })
        .count();
    assert_eq!(commands, 2);
}

#[test]
fn shrink_wrapped_builder_only_shows_the_first_three_rows() {
    let grid = GridView::builder(20, SliverGridDelegate::fixed_cross_axis_count(4), tile)
        .shrink_wrap(true);
    let mut p = Probe::new(grid);
    p.frame();
    assert!(p.visible(0) && p.visible(11));
    assert!(!p.visible(12));
}

#[test]
fn shrink_wrapped_builder_with_no_count_continues_after_a_touch_drag() {
    let controller = ScrollController::new();
    let grid = GridView::builder_unbounded(SliverGridDelegate::fixed_cross_axis_count(4), tile)
        .shrink_wrap(true)
        .controller(controller.clone());
    let mut p = Probe::new(grid);
    p.frame();
    assert!(p.visible(0) && p.visible(11));
    p.drag_y(-300., Duration::from_millis(300));
    p.now += Duration::from_millis(200);
    p.frame();
    assert!(controller.offset() > 0.);
    assert!(p.visible(13));
}

#[test]
fn a_null_returning_grid_builder_replaces_unknown_extent_with_the_last_row() {
    use incular_scroll::{ScrollNotificationType, ScrollbarStyle, scrollbar_geometry};

    let controller = ScrollController::new();
    let max_reports = Rc::new(RefCell::new(Vec::new()));
    let reports = max_reports.clone();
    let _metrics = controller.add_notification_listener(move |notification| {
        if notification.kind == ScrollNotificationType::Metrics {
            reports
                .borrow_mut()
                .push(notification.metrics.max_scroll_extent);
        }
        false
    });
    let seen = Rc::new(RefCell::new(Vec::new()));
    let grid = GridView::builder_unbounded(
        SliverGridDelegate::fixed_cross_axis_count(3)
            .cross_axis_spacing(16.)
            .main_axis_spacing(16.),
        {
            let seen = seen.clone();
            move |index| {
                seen.borrow_mut().push(index);
                (index < 12).then(|| tile(index))
            }
        },
    )
    .controller(controller.clone());
    let mut p = Probe::new(grid);
    let scrollbar = incular_widgets::RawScrollbar::new(controller.clone()).thumb_visibility(true);
    p.settle();
    assert_eq!(controller.metrics().max_scroll_extent, f32::INFINITY);
    assert!(
        controller.max_offset().is_finite(),
        "geometry must remain indexable"
    );
    assert_eq!(controller.offset(), 0.);
    assert!(!scrollbar_geometry(VIEW, &controller, ScrollbarStyle::default()).visible);
    assert_eq!(scrollbar.geometry(VIEW).thumb.size, Size::ZERO);
    assert!(!seen.borrow().contains(&12));
    p.drag_y(-1300., Duration::from_secs(13));
    p.settle();
    assert!(seen.borrow().contains(&12));
    assert_eq!(controller.max_offset(), 472.);
    assert_eq!(controller.metrics().max_scroll_extent, 472.);
    assert_eq!(controller.offset(), 472.);
    assert!(scrollbar_geometry(VIEW, &controller, ScrollbarStyle::default()).visible);
    assert!(scrollbar.geometry(VIEW).thumb.size.height > 0.);
    assert_eq!(max_reports.borrow().as_slice(), &[f32::INFINITY, 472.]);
}

fn changing_grid_delegate(before: SliverGridDelegate, after: SliverGridDelegate) {
    let built = Rc::new(RefCell::new(Vec::new()));
    let build_grid = |delegate| -> Widget {
        GridView::new(
            delegate,
            (0..40).map(|index| {
                let built = built.clone();
                Builder::new(move |_| {
                    built.borrow_mut().push(index);
                    tile(index)
                })
            }),
        )
        .into()
    };
    let mut p = Probe::new(build_grid(before));
    p.frame();
    assert_eq!(p.bounds(4).unwrap().size, Size::new(200., 200.));
    assert_eq!(
        *built.borrow(),
        (0..20).collect::<Vec<_>>(),
        "initial cache sequence"
    );
    assert_eq!(
        (0..40).filter(|i| p.visible(*i)).collect::<Vec<_>>(),
        (0..12).collect::<Vec<_>>()
    );
    built.borrow_mut().clear();
    let root = p.runtime.tree().root().unwrap();
    p.runtime
        .schedule_update(root, scene(build_grid(after)))
        .unwrap();
    p.frame();
    assert_eq!(p.bounds(3).unwrap().size, Size::new(400., 400.));
    assert_eq!(
        (0..40).filter(|i| p.visible(*i)).collect::<Vec<_>>(),
        (0..4).collect::<Vec<_>>()
    );
    assert_eq!(
        (0..40)
            .filter(|i| p.bounds(*i).is_some())
            .collect::<Vec<_>>(),
        (0..6).collect::<Vec<_>>()
    );
    assert_eq!(
        *built.borrow(),
        (0..20).collect::<Vec<_>>(),
        "replacement rebuilds the old cache before layout evicts slots"
    );
}

#[test]
fn fixed_cross_axis_count_relayout_updates_visible_and_cached_tiles() {
    changing_grid_delegate(
        SliverGridDelegate::fixed_cross_axis_count(4),
        SliverGridDelegate::fixed_cross_axis_count(2),
    );
}

#[test]
fn maximum_cross_axis_extent_relayout_updates_visible_and_cached_tiles() {
    changing_grid_delegate(
        SliverGridDelegate::max_cross_axis_extent(200.),
        SliverGridDelegate::max_cross_axis_extent(400.),
    );
}

#[test]
fn a_grid_reuses_explicit_child_descriptors_when_only_layout_changes() {
    for by_extent in [false, true] {
        let built = Rc::new(RefCell::new(Vec::new()));
        let children = (0..40)
            .map(|index| {
                let built = built.clone();
                Widget::from(Builder::new(move |_| {
                    built.borrow_mut().push(index);
                    tile(index)
                }))
            })
            .collect::<Vec<_>>();
        let grid = |columns| {
            let delegate = if by_extent {
                SliverGridDelegate::max_cross_axis_extent(800. / columns as f32)
            } else {
                SliverGridDelegate::fixed_cross_axis_count(columns)
            };
            GridView::new(delegate, children.iter().cloned())
        };
        let mut probe = Probe::new(grid(4));
        probe.frame();
        assert_eq!(*built.borrow(), (0..20).collect::<Vec<_>>());
        assert_eq!(probe.bounds(4).unwrap().size, Size::new(200., 200.));
        built.borrow_mut().clear();
        let root = probe.runtime.tree().root().unwrap();
        probe.runtime.schedule_update(root, scene(grid(2))).unwrap();
        probe.frame();
        assert!(
            built.borrow().is_empty(),
            "unchanged child descriptors rebuilt: {:?}",
            built.borrow()
        );
        assert_eq!(probe.bounds(3).unwrap().size, Size::new(400., 400.));
        assert!(probe.bounds(5).is_some());
        assert!(probe.bounds(6).is_none());
    }
}

#[test]
fn a_replaced_outgoing_grid_child_builds_before_cache_eviction() {
    let built = Rc::new(RefCell::new(Vec::new()));
    let build_tile = |index| {
        let built = built.clone();
        Widget::from(Builder::new(move |_| {
            built.borrow_mut().push(index);
            tile(index)
        }))
    };
    let mut children = (0..40).map(build_tile).collect::<Vec<_>>();
    let mut probe = Probe::new(GridView::count(4, children.iter().cloned()));
    probe.frame();
    assert_eq!(*built.borrow(), (0..20).collect::<Vec<_>>());
    built.borrow_mut().clear();
    children[19] = build_tile(19);
    children[39] = build_tile(39);
    let root = probe.runtime.tree().root().unwrap();
    probe
        .runtime
        .schedule_update(root, scene(GridView::count(2, children)))
        .unwrap();
    probe.frame();
    assert!(probe.bounds(19).is_none());
    assert_eq!(*built.borrow(), [19]);
}

#[test]
fn an_outgoing_grid_child_rebuilds_real_state_without_running_layout() {
    use incular_widgets::LayoutBuilder;

    struct Lifetime(Rc<RefCell<Vec<&'static str>>>);
    impl Drop for Lifetime {
        fn drop(&mut self) {
            self.0.borrow_mut().push("dispose");
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut children = (0..40)
        .map(|index| {
            if matches!(index, 18 | 19) {
                Widget::box_(Size::new(100., 100.), MARK)
            } else {
                tile(index)
            }
        })
        .collect::<Vec<_>>();
    let mut probe = Probe::new(GridView::count(4, children.iter().cloned()));
    probe.frame();
    let lifetime = events.clone();
    children[18] = Widget::with_mounted_value(
        move || {
            lifetime.borrow_mut().push("init");
            Lifetime(lifetime.clone())
        },
        |state, _| {
            state.0.borrow_mut().push("build");
            tile(18)
        },
    );
    let layout_events = events.clone();
    children[19] = LayoutBuilder::new(move |_, _| {
        layout_events.borrow_mut().push("layout");
        tile(19)
    })
    .into();
    let root = probe.runtime.tree().root().unwrap();
    probe
        .runtime
        .schedule_update(root, scene(GridView::count(2, children)))
        .unwrap();
    probe.frame();
    assert_eq!(*events.borrow(), ["init", "build", "dispose"]);
    assert!(probe.bounds(18).is_none());
    assert!(probe.bounds(19).is_none());
}

#[test]
fn a_replaced_grid_child_with_an_inherited_dependency_builds_once() {
    let built = Rc::new(RefCell::new(Vec::new()));
    let grid = |columns| {
        let built = built.clone();
        GridView::count(
            columns,
            (0..40).map(move |index| {
                let built = built.clone();
                Widget::from(Builder::new(move |context| {
                    assert_eq!(context.text_direction(), Some(TextDirection::Ltr));
                    built.borrow_mut().push(index);
                    tile(index)
                }))
            }),
        )
    };
    let mut probe = Probe::new(grid(4));
    probe.frame();
    assert_eq!(*built.borrow(), (0..20).collect::<Vec<_>>());
    built.borrow_mut().clear();
    let root = probe.runtime.tree().root().unwrap();
    probe.runtime.schedule_update(root, scene(grid(2))).unwrap();
    probe.frame();
    assert_eq!(*built.borrow(), (0..20).collect::<Vec<_>>());
}

#[test]
fn a_replaced_grid_child_keeps_its_global_key_during_an_internal_move() {
    use incular_widgets::{GlobalKey, internal::Key};
    let key = Key::Global(GlobalKey::new());
    let grid = |columns| {
        let key = key.clone();
        GridView::count(
            columns,
            (0..40).map(move |index| {
                if index == 5 {
                    Widget::from(Builder::new(move |_| tile(index))).with_key(key.clone())
                } else {
                    tile(index)
                }
            }),
        )
    };
    let mut probe = Probe::new(grid(4));
    probe.frame();
    let tree = probe.runtime.tree();
    let root = tree.root().unwrap();
    let original = tree.element_with_key(&key).unwrap();
    probe.runtime.schedule_update(root, scene(grid(2))).unwrap();
    probe.frame();
    assert_eq!(probe.runtime.tree().element_with_key(&key), Some(original));
    assert_eq!(probe.bounds(5).unwrap().origin, Offset::new(400., 800.));
}

#[test]
fn grid_reflow_refreshes_real_inherited_and_constraint_dependencies() {
    use incular_widgets::LayoutBuilder;

    let directions = Rc::new(RefCell::new(Vec::new()));
    let widths = Rc::new(RefCell::new(Vec::new()));
    let inherited = {
        let directions = directions.clone();
        Widget::from(Builder::new(move |context| {
            directions
                .borrow_mut()
                .push(context.text_direction().unwrap());
            tile(4)
        }))
    };
    let layout = {
        let widths = widths.clone();
        Widget::from(LayoutBuilder::new(move |_, constraints| {
            widths.borrow_mut().push(constraints.max_width());
            tile(5)
        }))
    };
    let children = (0..12)
        .map(|index| match index {
            4 => inherited.clone(),
            5 => layout.clone(),
            _ => tile(index),
        })
        .collect::<Vec<_>>();
    let grid = |columns, direction| {
        Directionality::new(
            direction,
            GridView::new(
                SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(55.),
                children.iter().cloned(),
            ),
        )
    };
    let mut probe = Probe::new(grid(4, TextDirection::Ltr));
    probe.frame();
    let tree = probe.runtime.tree();
    let root = tree.root().unwrap();
    let ids = [4_u64, 5_u64].map(|key| tree.element_with_key(&key.into()).unwrap());
    probe
        .runtime
        .schedule_update(root, scene(grid(2, TextDirection::Rtl)))
        .unwrap();
    probe.frame();
    let tree = probe.runtime.tree();
    assert_eq!(
        [4_u64, 5].map(|key| tree.element_with_key(&key.into()).unwrap()),
        ids
    );
    assert_eq!(directions.borrow().first(), Some(&TextDirection::Ltr));
    assert_eq!(directions.borrow().last(), Some(&TextDirection::Rtl));
    assert_eq!(*widths.borrow(), [200., 400.]);
    probe
        .runtime
        .schedule_update(root, scene(grid(2, TextDirection::Ltr)))
        .unwrap();
    probe.frame();
    assert_eq!(directions.borrow().last(), Some(&TextDirection::Ltr));
    assert_eq!(*widths.borrow(), [200., 400.]);
}

fn surviving_tile_state_across_column_change(independent: bool) {
    use incular_widgets::Semantics;
    use std::cell::Cell;

    for resize in [false, true] {
        let mounted = Rc::new(Cell::new(0));
        let attachments = Rc::new(RefCell::new(Vec::new()));
        let grid = |after| {
            let mounted = mounted.clone();
            let delegate = if resize {
                SliverGridDelegate::max_cross_axis_extent(200.)
            } else {
                SliverGridDelegate::fixed_cross_axis_count(if after { 2 } else { 4 })
            };
            let mut grid = GridView::new(
                delegate,
                (0..12).map(|index| {
                    if index != 5 {
                        return tile(index);
                    }
                    let mounted = mounted.clone();
                    let attachments = attachments.clone();
                    Widget::with_mounted_value_lifecycle(
                        move || {
                            let state = mounted.get();
                            mounted.set(state + 1);
                            (state, attachments.clone())
                        },
                        |(state, _), _| {
                            Semantics::new(Widget::box_(Size::new(100., 55.), MARK))
                                .label(format!("tile 5 state {state}"))
                                .into()
                        },
                        |(_, attachments)| attachments.borrow_mut().push(false),
                        |(_, attachments)| attachments.borrow_mut().push(true),
                    )
                    .with_key(5_u64)
                }),
            )
            .main_axis_extent(55.);
            if independent {
                grid = grid.find_child_index_callback(|_| None);
            }
            grid
        };
        let mut p = Probe::new(grid(false));
        p.frame();
        let original = p.runtime.tree().element_with_key(&5_u64.into()).unwrap();
        assert_eq!(p.bounds(5).unwrap().origin, Offset::new(200., 55.));
        assert_eq!(mounted.get(), 1);

        if resize {
            p.runtime
                .run_frame_at(Constraints::tight(Size::new(400., 600.)), p.now)
                .unwrap();
        } else {
            let root = p.runtime.tree().root().unwrap();
            p.runtime.schedule_update(root, scene(grid(true))).unwrap();
            p.frame();
        }
        assert_eq!(
            p.bounds(5).unwrap().origin,
            Offset::new(if resize { 200. } else { 400. }, 110.)
        );
        assert_eq!(
            p.runtime.tree().element_with_key(&5_u64.into()),
            Some(original),
            "surviving tile changed identity (resize={resize})"
        );
        assert_eq!(mounted.get(), 1, "tile state was recreated");
        assert!(attachments.borrow().is_empty(), "logical tile was detached");
    }
}

#[test]
fn regular_grid_keeps_a_surviving_tiles_state_across_column_changes() {
    surviving_tile_state_across_column_change(false);
}

#[test]
fn independently_owned_grid_keeps_a_surviving_tiles_state_across_column_changes() {
    surviving_tile_state_across_column_change(true);
}

#[test]
fn toggling_a_grid_index_lookup_keeps_the_same_mounted_tile() {
    use incular_widgets::{CustomScrollView, Sliver, SliverGrid, internal::Key};
    use std::cell::Cell;

    let mounts = Rc::new(Cell::new(0));
    let controller = ScrollController::new();
    let grid = |lookup, columns| {
        let mounts = mounts.clone();
        let mut sliver = SliverGrid::builder(
            12,
            SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(55.),
            move |index| {
                if index != 5 {
                    return tile(index);
                }
                let mounts = mounts.clone();
                Widget::with_mounted_value(
                    move || mounts.set(mounts.get() + 1),
                    |_, _| Widget::box_(Size::new(100., 55.), MARK),
                )
                .with_key(5_u64)
            },
        );
        if lookup {
            sliver = sliver.find_child_index_callback(|key| match key {
                Key::Value(id) => Some(*id as usize),
                _ => None,
            });
        }
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).controller(controller.clone())
    };

    for initial_lookup in [false, true] {
        mounts.set(0);
        let mut probe = Probe::new(grid(initial_lookup, 4));
        probe.frame();
        let tree = probe.runtime.tree();
        let root = tree.root().unwrap();
        let original = tree.element_with_key(&5_u64.into()).unwrap();
        assert_eq!(probe.bounds(5).unwrap().origin, Offset::new(200., 55.));

        for (lookup, columns, expected) in [
            (!initial_lookup, 2, Offset::new(400., 110.)),
            (initial_lookup, 4, Offset::new(200., 55.)),
        ] {
            probe
                .runtime
                .schedule_update(root, scene(grid(lookup, columns)))
                .unwrap();
            probe.frame();
            assert_eq!(probe.bounds(5).unwrap().origin, expected);
            assert_eq!(
                probe.runtime.tree().element_with_key(&5_u64.into()),
                Some(original)
            );
            assert_eq!(mounts.get(), 1);
        }
    }
}

#[test]
fn a_user_row_is_not_confused_with_the_generated_grid_row() {
    use incular_widgets::Row;

    let grid = |lookup| {
        let mut grid = GridView::builder(
            6,
            SliverGridDelegate::fixed_cross_axis_count(2).main_axis_extent(55.),
            move |index| {
                if index == 0 {
                    Row::new([tile(100)]).into()
                } else {
                    tile(index)
                }
            },
        );
        if lookup {
            grid = grid.find_child_index_callback(|_| None);
        }
        grid
    };

    let mut probe = Probe::new(grid(false));
    probe.frame();
    let root = probe.runtime.tree().root().unwrap();
    let marker = probe
        .runtime
        .tree()
        .element_with_key(&100_u64.into())
        .unwrap();
    let user_row = probe.runtime.tree().parent(marker).unwrap();
    for lookup in [true, false] {
        probe
            .runtime
            .schedule_update(root, scene(grid(lookup)))
            .unwrap();
        probe.frame();
        assert_eq!(
            probe.runtime.tree().element_with_key(&100_u64.into()),
            Some(marker)
        );
        assert_eq!(probe.runtime.tree().parent(marker), Some(user_row));
        assert_eq!(probe.bounds(100).unwrap().origin, Offset::ZERO);
    }
}

#[test]
fn a_grid_index_lookup_change_keeps_a_focused_and_parked_editor() {
    use incular_text::TextEditingController;
    use incular_widgets::{EditableText, FocusNode};

    let controller = ScrollController::new();
    let focus = FocusNode::new();
    let text = TextEditingController::new();
    let grid = |lookup, columns| {
        let focus = focus.clone();
        let text = text.clone();
        let mut grid = GridView::builder(
            120,
            SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(55.),
            move |index| {
                if index == 5 {
                    Widget::from(
                        EditableText::new(text.clone())
                            .focus_node(focus.clone())
                            .text_direction(TextDirection::Ltr),
                    )
                    .with_key(5_u64)
                } else {
                    tile(index)
                }
            },
        )
        .cache_extent(0.)
        .controller(controller.clone());
        if lookup {
            grid = grid.find_child_index_callback(|_| None);
        }
        grid
    };

    let mut probe = Probe::new(grid(false, 4));
    probe.frame();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = probe.runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(210., 65.),
        });
    }
    probe.frame();
    let editor = probe.runtime.focused_element().unwrap();
    let client = probe.runtime.flutter_text_input_configuration().unwrap().0;
    let root = probe.runtime.tree().root().unwrap();
    assert!(controller.jump_to(900.));
    probe.frame();
    assert!(!probe.visible(5));

    for (lookup, columns, expected, input) in [
        (true, 2, Offset::new(400., 110.), "x"),
        (false, 4, Offset::new(200., 55.), "y"),
    ] {
        probe
            .runtime
            .schedule_update(root, scene(grid(lookup, columns)))
            .unwrap();
        probe.frame();
        assert!(!probe.visible(5));
        assert_eq!(probe.runtime.focused_element(), Some(editor));
        assert_eq!(
            probe.runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert!(controller.jump_to(0.));
        probe.frame();
        assert_eq!(probe.bounds(5).unwrap().origin, expected);
        let _ = probe.runtime.handle_input(InputEvent::Text(input.into()));
        assert!(controller.jump_to(900.));
        probe.frame();
    }
    assert_eq!(text.text(), "xy");
}

#[test]
fn regular_grid_reflow_preserves_editor_focus_and_text_input_client() {
    use incular_text::TextEditingController;
    use incular_widgets::{EditableText, FocusNode};

    let focus = FocusNode::new();
    let text = TextEditingController::new();
    let grid = |columns| {
        GridView::count(
            columns,
            (0..12).map(|index| {
                if index == 5 {
                    Widget::from(
                        EditableText::new(text.clone())
                            .focus_node(focus.clone())
                            .text_direction(TextDirection::Ltr),
                    )
                    .with_key(5_u64)
                } else {
                    tile(index)
                }
            }),
        )
        .main_axis_extent(55.)
    };
    let mut p = Probe::new(grid(4));
    p.frame();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = p.runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(210., 65.),
        });
    }
    p.frame();
    let editor = p.runtime.focused_element().unwrap();
    let client = p.runtime.flutter_text_input_configuration().unwrap().0;
    let root = p.runtime.tree().root().unwrap();
    p.runtime.schedule_update(root, scene(grid(2))).unwrap();
    p.frame();
    assert_eq!(p.runtime.focused_element(), Some(editor));
    assert!(focus.has_primary_focus());
    assert_eq!(
        p.runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    let _ = p.runtime.handle_input(InputEvent::Text("x".into()));
    assert_eq!(text.text(), "x");
}

#[test]
fn parked_grid_tile_keeps_its_state_until_revealed_after_reflow() {
    use incular_widgets::{KeepAlive, Semantics};
    use std::cell::Cell;

    let controller = ScrollController::new();
    let mounted = Rc::new(Cell::new(0));
    let grid = |columns| {
        GridView::count(
            columns,
            (0..120).map(|index| {
                if index != 5 {
                    return tile(index);
                }
                let mounted = mounted.clone();
                KeepAlive::new(
                    true,
                    Widget::with_mounted_value(
                        move || {
                            let state = mounted.get();
                            mounted.set(state + 1);
                            state
                        },
                        |state, _| {
                            Semantics::new(Widget::box_(Size::new(100., 55.), MARK))
                                .label(format!("parked tile state {state}"))
                                .into()
                        },
                    )
                    .with_key(5_u64),
                )
                .into()
            }),
        )
        .main_axis_extent(55.)
        .controller(controller.clone())
    };
    let mut p = Probe::new(grid(4));
    p.frame();
    let id = p.runtime.tree().element_with_key(&5_u64.into()).unwrap();
    let visible = |p: &Probe| {
        p.runtime.tree().semantics().iter().any(|(_, node)| {
            node.label.as_deref() == Some("parked tile state 0") && !node.state.hidden
        })
    };
    assert!(visible(&p));
    assert!(controller.jump_to(900.));
    p.frame();
    assert!(!visible(&p));
    let root = p.runtime.tree().root().unwrap();
    p.runtime.schedule_update(root, scene(grid(2))).unwrap();
    p.frame();
    assert!(!visible(&p));
    assert_eq!(p.runtime.tree().element_with_key(&5_u64.into()), Some(id));
    assert_eq!(mounted.get(), 1);

    assert!(controller.jump_to(0.));
    p.frame();
    assert_eq!(p.runtime.tree().element_with_key(&5_u64.into()), Some(id));
    assert_eq!(p.bounds(5).unwrap().origin, Offset::new(400., 110.));
    assert!(visible(&p));
    assert_eq!(mounted.get(), 1);
}

#[test]
fn grid_reflow_retains_a_tile_beside_other_slivers() {
    use incular_widgets::{CustomScrollView, Sliver, SliverGrid, SliverToBoxAdapter};
    use std::cell::Cell;

    let mounted = Rc::new(Cell::new(0));
    let scene_grid = |columns| {
        let slivers: [Box<dyn Sliver>; 3] = [
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(40.))),
            Box::new(SliverGrid::list(
                SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(55.),
                (0..12).map(|index| {
                    if index != 5 {
                        return tile(index);
                    }
                    let mounted = mounted.clone();
                    Widget::with_mounted_value(
                        move || mounted.set(mounted.get() + 1),
                        |_, _| tile(55),
                    )
                    .with_key(5_u64)
                }),
            )),
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(140.))),
        ];
        CustomScrollView::new(slivers)
    };
    let mut p = Probe::new(scene_grid(4));
    p.frame();
    let id = p.runtime.tree().element_with_key(&5_u64.into()).unwrap();
    assert_eq!(p.bounds(5).unwrap().origin, Offset::new(200., 95.));
    let root = p.runtime.tree().root().unwrap();
    p.runtime
        .schedule_update(root, scene(scene_grid(2)))
        .unwrap();
    p.frame();
    assert_eq!(p.bounds(5).unwrap().origin, Offset::new(400., 150.));
    assert_eq!(p.runtime.tree().element_with_key(&5_u64.into()), Some(id));
    assert_eq!(mounted.get(), 1);
}

fn moved_tile(index: usize, swapped: bool) -> usize {
    match (index, swapped) {
        (0, true) => 5,
        (5, true) => 0,
        _ => index,
    }
}

#[test]
fn grid_view_only_calls_the_index_lookup_when_rebuilding_cached_children() {
    use incular_widgets::internal::Key;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let grid = |count| {
        let calls = calls.clone();
        GridView::builder(count, SliverGridDelegate::fixed_cross_axis_count(4), tile)
            .controller(controller.clone())
            .find_child_index_callback(move |key| {
                calls.borrow_mut().push(key.clone());
                None
            })
    };
    let mut p = Probe::new(grid(7));
    p.frame();
    assert!(calls.borrow().is_empty());
    p.runtime
        .schedule_update(p.runtime.tree().root().unwrap(), scene(grid(77)))
        .unwrap();
    p.frame();
    assert!(calls.borrow().contains(&Key::from(0_u64)));
    calls.borrow_mut().clear();
    assert!(controller.jump_to(800.));
    p.frame();
    assert!(calls.borrow().is_empty());
}

#[test]
fn grid_view_relocates_mounted_and_parked_tiles_across_rows() {
    use incular_widgets::{KeepAlive, Semantics, internal::Key};
    use std::cell::Cell;

    const COLORS: [Color; 2] = [Color::rgba(255, 0, 1, 255), Color::rgba(1, 0, 255, 255)];
    for parked in [false, true] {
        let controller = ScrollController::new();
        let next_state = Rc::new(Cell::new(0));
        let grid = |swapped| {
            let next_state = next_state.clone();
            GridView::builder(
                60,
                SliverGridDelegate::fixed_cross_axis_count(4),
                move |index| {
                    let id = moved_tile(index, swapped);
                    if id != 0 && id != 5 {
                        return tile(id);
                    }
                    let color = COLORS[usize::from(id == 5)];
                    let next_state = next_state.clone();
                    let child = Widget::with_mounted_value(
                        move || {
                            let state = next_state.get();
                            next_state.set(state + 1);
                            state
                        },
                        move |state, _| {
                            Semantics::new(Widget::box_(Size::new(100., 100.), color))
                                .label(format!("state {id}: {state}"))
                                .container(true)
                                .into()
                        },
                    )
                    .with_key(id as u64);
                    KeepAlive::new(true, child).into()
                },
            )
            .cache_extent(0.)
            .controller(controller.clone())
            .find_child_index_callback(move |key| match key {
                Key::Value(id) => Some(moved_tile(*id as usize, swapped)),
                _ => None,
            })
        };

        let mut p = Probe::new(grid(false));
        let elements = |p: &Probe| {
            [0_u64, 5].map(|id| p.runtime.tree().element_with_key(&Key::from(id)).unwrap())
        };
        let labels = |p: &Probe| {
            let mut labels: Vec<_> = p
                .runtime
                .tree()
                .semantics()
                .iter()
                .filter_map(|(_, node)| node.label.as_deref())
                .filter(|label| label.starts_with("state "))
                .map(str::to_owned)
                .collect();
            labels.sort();
            labels
        };
        let painted = |list: &DisplayList, expected| {
            for color in COLORS {
                assert_eq!(list.expanded().commands().iter().filter(|command| {
                    matches!(command, PaintCommand::Rect { color: actual, .. } if *actual == color)
                }).count(), expected);
            }
        };
        painted(&p.frame(), 1);
        let before = elements(&p);
        let states = labels(&p);
        assert_eq!(
            states.len(),
            2,
            "both state markers are initially accessible"
        );
        let positions = [0, 5].map(|index| p.bounds(index).unwrap().origin);
        if parked {
            assert!(controller.jump_to(1400.));
            painted(&p.frame(), 0);
            assert_eq!(elements(&p), before);
            assert!(labels(&p).is_empty());
        }

        p.runtime
            .schedule_update(p.runtime.tree().root().unwrap(), scene(grid(true)))
            .unwrap();
        let after = p.frame();
        assert_eq!(elements(&p), before, "parked={parked}");
        if parked {
            painted(&after, 0);
            assert!(labels(&p).is_empty());
            assert!(controller.jump_to(0.));
            painted(&p.frame(), 1);
        } else {
            painted(&after, 1);
        }
        assert_eq!(elements(&p), before);
        assert_eq!(labels(&p), states);
        assert_eq!(
            [0, 5].map(|index| p.bounds(index).unwrap().origin),
            [positions[1], positions[0]]
        );
        assert_eq!(next_state.get(), 2, "neither tile initialized again");
    }
}

#[test]
fn horizontal_grid_only_builds_the_destination_cache_after_large_jumps() {
    use incular_config::Axis;

    let controller = ScrollController::new();
    let built = Rc::new(RefCell::new(Vec::new()));
    let children = (0..80).map(|index| {
        let built = built.clone();
        Widget::from(Builder::new(move |_| {
            built.borrow_mut().push(index);
            tile(index)
        }))
    });
    let grid = GridView::new(
        SliverGridDelegate::max_cross_axis_extent(200.).child_aspect_ratio(0.75),
        children,
    )
    .scroll_direction(Axis::Horizontal)
    .controller(controller.clone());
    let mut p = Probe::new(grid);
    for (offset, materialized, visible) in [
        (0., 0..12, 0..9),
        (3025., 30..48, 33..45),
        (975., 6..24, 9..21),
    ] {
        if offset != 0. {
            assert!(controller.jump_to(offset));
        }
        assert!(
            built.borrow().is_empty(),
            "jump itself must not build children"
        );
        p.frame();
        assert_eq!(
            std::mem::take(&mut *built.borrow_mut()),
            materialized.collect::<Vec<_>>()
        );
        assert_eq!(
            (0..80)
                .filter(|index| p.visible(*index))
                .collect::<Vec<_>>(),
            visible.collect::<Vec<_>>()
        );
        let size = p
            .bounds(if offset == 0. {
                4
            } else if offset == 3025. {
                34
            } else {
                10
            })
            .unwrap()
            .size;
        assert!((size.width - 200. / 0.75).abs() < 0.001);
        assert_eq!(size.height, 200.);
    }
}

#[test]
fn count_and_extent_grids_dispatch_taps_to_the_visible_tiles_after_dragging() {
    use incular_core::DragStartBehavior;
    use incular_widgets::GestureDetector;

    for count_constructor in [true, false] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let tiles = (0..50).map(|index| {
            let calls = calls.clone();
            Widget::from(GestureDetector::new(tile(index)).on_tap(move || {
                calls.borrow_mut().push(index);
            }))
        });
        let grid = if count_constructor {
            GridView::count(4, tiles)
        } else {
            GridView::extent(200., tiles)
        };
        let mut p = Probe::new(grid.drag_start_behavior(DragStartBehavior::Down));
        p.frame();
        let center = |p: &Probe, index| {
            let rect = p.bounds(index).unwrap();
            rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5)
        };
        let gesture = |p: &mut Probe, index, delta: f32| {
            let start = center(p, index);
            let event = |p: &mut Probe, phase, y| {
                let _ = p.runtime.handle_input_at(
                    InputEvent::PointerWithMetadata {
                        pointer: 1,
                        device: 0,
                        kind: PointerDeviceKind::Touch,
                        buttons: if phase == PointerPhase::Up {
                            0
                        } else {
                            PRIMARY_POINTER_BUTTON
                        },
                        button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                        sample: PointerSampleMetadata::EMPTY,
                        phase,
                        position: start + Offset::new(0., y),
                    },
                    p.now,
                );
            };
            event(p, PointerPhase::Down, 0.);
            if delta != 0. {
                event(p, PointerPhase::Move, delta.signum() * 21.);
                event(p, PointerPhase::Move, delta);
            }
            // Keep timestamps fixed, as the pinned fixture's tester.drag does.
            event(p, PointerPhase::Up, delta);
            p.frame();
        };
        let tap = |p: &mut Probe, index| {
            assert!(
                p.visible(index),
                "tile {index} must be visible before a tap"
            );
            gesture(p, index, 0.);
            assert_eq!(std::mem::take(&mut *calls.borrow_mut()), [index]);
        };

        assert_eq!(p.bounds(3).unwrap().size, Size::new(200., 200.));
        for index in 0..8 {
            tap(&mut p, index);
        }
        assert!(!p.visible(12) && !p.visible(27));
        if count_constructor {
            gesture(&mut p, 3, -200.);
            assert!(calls.borrow().is_empty(), "a drag is not a tap");
            assert!((0..4).all(|index| !p.visible(index)));
            for index in 4..12 {
                tap(&mut p, index);
            }
            gesture(&mut p, 7, -4000.);
        } else {
            gesture(&mut p, 3, -4000.);
        }
        assert!(calls.borrow().is_empty());
        assert!(!p.visible(0));
        assert_eq!(center(&p, 41), Offset::new(300., 100.));
        tap(&mut p, 41);
        if count_constructor {
            assert!(!p.visible(37));
            gesture(&mut p, 41, 200.);
            assert!(calls.borrow().is_empty());
            tap(&mut p, 41);
            tap(&mut p, 37);
        }
    }
}
#[test]
fn two_grids_keep_independent_state_at_the_same_local_tile_index() {
    two_grids_keep_independent_state(false, GridLaneWrapper::None);
}

#[test]
fn nested_grid_lanes_keep_independent_state_on_column_change() {
    two_grids_keep_independent_state(true, GridLaneWrapper::None);
}

#[test]
fn decorated_nested_grid_adopts_tiles_at_the_full_scope_depth() {
    two_grids_keep_independent_state(true, GridLaneWrapper::Decoration);
}

#[test]
fn opacity_and_clipping_do_not_interrupt_nested_grid_reflow() {
    two_grids_keep_independent_state(true, GridLaneWrapper::Opacity);
    two_grids_keep_independent_state(true, GridLaneWrapper::ClippedOpacity);
}

#[test]
fn a_nested_semantic_lane_keeps_its_annotation_and_tile_state() {
    two_grids_keep_independent_state(true, GridLaneWrapper::Semantics);
}

#[derive(Clone, Copy)]
enum GridLaneWrapper {
    None,
    Decoration,
    Opacity,
    ClippedOpacity,
    Semantics,
}

fn two_grids_keep_independent_state(nested: bool, paint: GridLaneWrapper) {
    use incular_widgets::{
        BoxDecoration, CustomScrollView, DecoratedSliver, Semantics, Sliver, SliverClipRect,
        SliverCrossAxisGroup, SliverGrid, SliverMainAxisGroup, SliverOpacity, SliverSemantics,
        SliverToBoxAdapter,
    };
    use std::cell::Cell;
    let mounts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let build = |columns| {
        let slivers: Vec<Box<dyn Sliver>> = (0..2)
            .map(|scope| {
                let mounted = mounts[scope].clone();
                let grid = SliverGrid::list(
                    SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(30.),
                    (0..8).map(move |i| {
                        let id = 100 * scope + i;
                        if i != 5 {
                            return tile(id);
                        }
                        let mounted = mounted.clone();
                        Widget::with_mounted_value(
                            move || {
                                let n = mounted.get();
                                mounted.set(n + 1);
                                n
                            },
                            move |state, _| {
                                Semantics::new(Widget::box_(Size::new(50., 30.), MARK))
                                    .label(format!("tile {id}: {state}"))
                                    .into()
                            },
                        )
                        .with_key(id as u64)
                    }),
                );
                if scope != 1 {
                    return Box::new(grid) as Box<dyn Sliver>;
                }
                match paint {
                    GridLaneWrapper::None => Box::new(grid),
                    GridLaneWrapper::Decoration => Box::new(DecoratedSliver::new_box(
                        BoxDecoration::new().color(Color::WHITE),
                        grid,
                    )),
                    GridLaneWrapper::Opacity => Box::new(SliverOpacity::new(0.5, grid)),
                    GridLaneWrapper::ClippedOpacity => {
                        Box::new(SliverClipRect::new(SliverOpacity::new(0.5, grid)))
                    }
                    GridLaneWrapper::Semantics => Box::new(SliverSemantics::new(
                        || {
                            Semantics::default()
                                .label("second lane")
                                .container(true)
                                .explicit_child_nodes(true)
                        },
                        grid,
                    )),
                }
            })
            .collect();
        if nested {
            let header = SliverToBoxAdapter::new(SizedBox::new().height(40.));
            let lanes = SliverCrossAxisGroup::new(slivers);
            let group: [Box<dyn Sliver>; 2] = [Box::new(header), Box::new(lanes)];
            CustomScrollView::new([Box::new(SliverMainAxisGroup::new(group)) as Box<dyn Sliver>])
        } else {
            CustomScrollView::new(slivers)
        }
    };
    let mut p = Probe::new(build(4));
    p.frame();
    let ids =
        |p: &Probe| [5_u64, 105].map(|id| p.runtime.tree().element_with_key(&id.into()).unwrap());
    let annotation = |p: &Probe| {
        p.runtime
            .tree()
            .semantics()
            .iter()
            .find_map(|(id, node)| (node.label.as_deref() == Some("second lane")).then_some(id))
    };
    let before = ids(&p);
    let old_annotation = matches!(paint, GridLaneWrapper::Semantics)
        .then(|| annotation(&p).expect("lane annotation"));

    let initial = if nested {
        [Offset::new(100., 70.), Offset::new(500., 70.)]
    } else {
        [Offset::new(200., 30.), Offset::new(200., 90.)]
    };
    assert_eq!([5, 105].map(|i| p.bounds(i).unwrap().origin), initial);
    let root = p.runtime.tree().root().unwrap();
    p.runtime.schedule_update(root, scene(build(2))).unwrap();
    p.frame();
    let final_positions = if nested {
        [Offset::new(200., 100.), Offset::new(600., 100.)]
    } else {
        [Offset::new(400., 60.), Offset::new(400., 180.)]
    };
    assert_eq!(
        [5, 105].map(|i| p.bounds(i).unwrap().origin),
        final_positions
    );
    assert_eq!(ids(&p), before);
    if let Some(old) = old_annotation {
        assert_eq!(annotation(&p), Some(old));
    }
    assert_eq!(mounts.each_ref().map(|count| count.get()), [1, 1]);
}

#[test]
fn layout_built_grid_preserves_the_tile_when_viewport_width_changes() {
    use incular_widgets::{CustomScrollView, Sliver, SliverGrid, SliverLayoutBuilder};
    use std::cell::Cell;
    let mounts = Rc::new(Cell::new(0));
    let widths = Rc::new(RefCell::new(Vec::new()));
    let grid = SliverLayoutBuilder::sliver({
        let mounts = mounts.clone();
        let widths = widths.clone();
        move |constraints| {
            widths.borrow_mut().push(constraints.cross_axis_extent);
            let columns = if constraints.cross_axis_extent > 400. {
                4
            } else {
                2
            };
            let mounts = mounts.clone();
            Box::new(SliverGrid::list(
                SliverGridDelegate::fixed_cross_axis_count(columns).main_axis_extent(30.),
                (0..8).map(move |index| {
                    if index != 5 {
                        return tile(index);
                    }
                    let mounts = mounts.clone();
                    Widget::with_mounted_value(
                        move || mounts.set(mounts.get() + 1),
                        |_, _| tile(55),
                    )
                    .with_key(5_u64)
                }),
            ))
        }
    });
    let mut p = Probe::new(CustomScrollView::new([Box::new(grid) as Box<dyn Sliver>]));
    p.frame();
    let original = p.runtime.tree().element_with_key(&5_u64.into()).unwrap();
    assert_eq!(p.bounds(5).unwrap().origin, Offset::new(200., 30.));
    p.runtime
        .run_frame_at(Constraints::tight(Size::new(400., 600.)), p.now)
        .unwrap();
    assert_eq!(p.bounds(5).unwrap().origin, Offset::new(200., 60.));
    assert_eq!(
        p.runtime.tree().element_with_key(&5_u64.into()),
        Some(original)
    );
    assert_eq!(mounts.get(), 1);
    assert!(
        widths
            .borrow()
            .windows(2)
            .any(|samples| samples == [800., 400.])
    );
}

#[test]
fn an_explicit_grid_moves_keyed_state_to_a_new_row_without_a_callback() {
    use incular_widgets::KeepAlive;
    use std::cell::Cell;

    for parked in [false, true] {
        let controller = ScrollController::new();
        let mounts = Rc::new(Cell::new(0));
        let grid = |swapped| {
            let mounts = mounts.clone();
            GridView::count(
                4,
                (0..120).map(move |slot| {
                    let index = moved_tile(slot, swapped);
                    if !matches!(index, 0 | 5) {
                        return tile(index);
                    }
                    let mounts = mounts.clone();
                    let inner = Widget::with_mounted_value(
                        move || mounts.set(mounts.get() + 1),
                        move |_, _| Widget::box_(Size::new(100., 55.), MARK),
                    );
                    Widget::from(KeepAlive::new(true, inner)).with_key(index as u64)
                }),
            )
            .main_axis_extent(55.)
            .cache_extent(0.)
            .controller(controller.clone())
        };

        let mut probe = Probe::new(grid(false));
        probe.frame();
        let ids = |probe: &Probe| {
            [0_u64, 5].map(|key| probe.runtime.tree().element_with_key(&key.into()).unwrap())
        };
        let before = ids(&probe);
        let positions = [0, 5].map(|key| probe.bounds(key).unwrap().origin);
        if parked {
            assert!(controller.jump_to(1000.));
            probe.frame();
            assert_eq!(ids(&probe), before);
            assert!(!probe.visible(0));
            assert!(!probe.visible(5));
        }
        let root = probe.runtime.tree().root().unwrap();
        probe
            .runtime
            .schedule_update(root, scene(grid(true)))
            .unwrap();
        probe.frame();
        assert_eq!(ids(&probe), before, "parked={parked}");
        if parked {
            assert!(!probe.visible(0));
            assert!(!probe.visible(5));
            assert!(controller.jump_to(0.));
            probe.frame();
        }
        assert_eq!(
            [0, 5].map(|id| probe.bounds(id).unwrap().origin),
            [positions[1], positions[0]]
        );
        assert_eq!(mounts.get(), 2);
    }
}

#[test]
fn a_moved_static_grid_key_displaces_the_old_occupant_during_reflow() {
    let grid = |after| {
        GridView::count(
            if after { 2 } else { 4 },
            (0..40).map(move |index| match (after, index) {
                (true, 0) => tile(5),
                (true, 5) => tile(40),
                (false, 0) => Widget::from(SizedBox::new().child(tile(0))),
                _ => tile(index),
            }),
        )
    };
    let mut probe = Probe::new(grid(false));
    probe.frame();
    let tree = probe.runtime.tree();
    let root = tree.root().unwrap();
    let keyed = tree.element_with_key(&5_u64.into()).unwrap();
    probe
        .runtime
        .schedule_update(root, scene(grid(true)))
        .unwrap();
    probe.frame();
    assert_eq!(
        probe.runtime.tree().element_with_key(&5_u64.into()),
        Some(keyed)
    );
    assert_eq!(probe.bounds(5).unwrap().origin, Offset::ZERO);
    assert!(probe.bounds(0).is_none());
    assert_eq!(probe.bounds(40).unwrap().origin, Offset::new(400., 800.));
}

#[test]
fn a_newly_enabled_grid_lookup_controls_a_keyed_move() {
    use incular_widgets::{KeepAlive, internal::Key};
    use std::cell::Cell;

    for (remap, parked) in [(true, false), (false, false), (true, true), (false, true)] {
        let controller = ScrollController::new();
        let initialized = Rc::new(Cell::new(0));
        let lookup_calls = Rc::new(Cell::new(0));
        let grid = |swapped| {
            let initialized = initialized.clone();
            let mut grid = GridView::builder(
                120,
                SliverGridDelegate::fixed_cross_axis_count(4).main_axis_extent(55.),
                move |slot| {
                    let index = moved_tile(slot, swapped);
                    if index == 5 {
                        let initialized = initialized.clone();
                        let editor = Widget::with_mounted_value(
                            move || initialized.set(initialized.get() + 1),
                            |_, _| Widget::box_(Size::new(200., 55.), MARK),
                        );
                        Widget::from(KeepAlive::new(true, editor)).with_key(5_u64)
                    } else {
                        tile(index)
                    }
                },
            )
            .controller(controller.clone())
            .cache_extent(0.);
            if swapped {
                let lookup_calls = lookup_calls.clone();
                grid = grid.find_child_index_callback(move |key| {
                    if key == &Key::from(5_u64) {
                        lookup_calls.set(lookup_calls.get() + 1);
                    }
                    match key {
                        Key::Value(id) if remap => Some(moved_tile(*id as usize, true)),
                        _ => None,
                    }
                });
            }
            grid
        };
        let mut probe = Probe::new(grid(false));
        probe.frame();
        let tree = probe.runtime.tree();
        let root = tree.root().unwrap();
        let before = tree.element_with_key(&5_u64.into()).unwrap();
        if parked {
            assert!(controller.jump_to(1000.));
            probe.frame();
            assert!(!probe.visible(5));
        }
        probe
            .runtime
            .schedule_update(root, scene(grid(true)))
            .unwrap();
        probe.frame();
        if parked {
            assert!(!probe.visible(5));
            assert!(controller.jump_to(0.));
            probe.frame();
        }
        assert_eq!(lookup_calls.get(), 1);
        let after = probe
            .runtime
            .tree()
            .element_with_key(&5_u64.into())
            .unwrap();
        assert_eq!(after == before, remap);
        assert_eq!(initialized.get(), if remap { 1 } else { 2 });
        assert_eq!(probe.bounds(5).unwrap().origin, Offset::ZERO);
    }
}

//! Uncovered AnimatedSwitcher registrations using mounted frame and state identity.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    AnimatedSwitcher, Center, Column, Directionality, SizeTransition, SizedBox, StatefulBuilder,
    Text, Widget,
    internal::{ElementId, RenderKind},
};

const DURATION: Duration = Duration::from_millis(100);

struct Rig {
    runtime: Runtime,
    zero: Instant,
}

impl Rig {
    fn new(root: Widget) -> Self {
        let mut rig = Self {
            runtime: Runtime::new(root).unwrap(),
            zero: Instant::now(),
        };
        rig.frame(0);
        rig
    }

    fn frame(&mut self, ms: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.zero + Duration::from_millis(ms),
            )
            .unwrap();
    }

    fn replace(&mut self, root: Widget, ms: u64) {
        let element = self.runtime.tree().root().unwrap();
        self.runtime.schedule_update(element, root).unwrap();
        self.frame(ms);
        self.frame(ms);
    }

    fn find(&self, key: &str) -> Option<ElementId> {
        self.runtime.tree().element_with_key(&key.into())
    }

    fn alphas(&self) -> Vec<f32> {
        let tree = self.runtime.tree();
        let mut queue = vec![tree.root().unwrap()];
        let mut alphas = Vec::new();
        while let Some(element) = queue.pop() {
            if let Some(RenderKind::Opacity { alpha, .. }) = tree
                .render_id(element)
                .and_then(|render| tree.render_object_kind(render))
            {
                alphas.push(*alpha);
            } else if let Some(children) = tree.children(element) {
                queue.extend(children.iter().rev().copied());
            }
        }
        alphas
    }
}

fn switcher(child: Widget) -> Widget {
    AnimatedSwitcher::new(DURATION, Some(child)).into()
}

#[test]
fn replacing_a_switcher_does_not_leave_an_animation_scheduled() {
    let wrap = |child: Widget| Widget::from(Center::new(child));
    for active in [false, true] {
        let mut rig = Rig::new(wrap(switcher(
            Widget::box_(Size::new(100., 100.), Color::BLACK).with_key("A"),
        )));
        if active {
            rig.replace(
                wrap(switcher(
                    Widget::box_(Size::new(100., 100.), Color::WHITE).with_key("B"),
                )),
                0,
            );
        }
        rig.frame(50);
        assert_eq!(rig.runtime.frame_requested(), active);
        rig.replace(
            wrap(Widget::box_(
                Size::new(100., 100.),
                Color::rgba(255, 0, 0, 255),
            )),
            50,
        );
        rig.frame(150);
        assert!(rig.alphas().is_empty());
        assert!(!rig.runtime.frame_requested());
    }
}

#[test]
fn animated_size_transitions_stay_keyed_when_the_current_child_is_removed() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let descriptor = |child: Option<Widget>| {
        let seen = seen.clone();
        let view = AnimatedSwitcher::new(DURATION, child)
            .animated_transition_builder(|child, animation| {
                Widget::from(SizeTransition::new(animation, child)).with_key("size-transition")
            })
            .layout_builder(move |current, previous| {
                let children: Vec<_> = current.into_iter().chain(previous).collect();
                *seen.borrow_mut() = children.iter().map(|child| child.key().cloned()).collect();
                Widget::from(Column::new(children)).with_key("custom-column")
            });
        Directionality::new(TextDirection::Rtl, view).into()
    };
    let mut rig = Rig::new(descriptor(Some(SizedBox::square(100.).into())));
    let column = rig.find("custom-column").unwrap();
    let initial_keys = seen.borrow().clone();
    assert_eq!(initial_keys.len(), 1);
    assert!(initial_keys[0].is_some());
    let transition = rig.find("size-transition").unwrap();
    let initial = rig.runtime.tree().element_layout_size(transition).unwrap();
    assert_eq!(initial.height, 100.);

    rig.replace(descriptor(None), 0);
    rig.frame(50);
    assert_eq!(rig.find("custom-column"), Some(column));
    assert_eq!(*seen.borrow(), initial_keys);
    let outgoing = rig.find("size-transition").unwrap();
    assert_eq!(
        rig.runtime.tree().element_layout_size(outgoing),
        Some(Size::new(initial.width, 50.))
    );
}

#[test]
fn overlapping_fades_keep_their_stateful_children_until_each_finishes() {
    let body = |key: &str| {
        Widget::from(StatefulBuilder::new(|_, _| SizedBox::square(50.).into())).with_key(key)
    };
    let mut rig = Rig::new(switcher(body("A")));
    let a = rig.find("A").unwrap();
    assert_eq!(rig.alphas(), [1.]);
    rig.replace(switcher(body("B")), 0);
    let b = rig.find("B").unwrap();
    rig.frame(50);
    assert_eq!(rig.alphas(), [0.5, 0.5]);
    assert_eq!(rig.find("A"), Some(a));
    assert_eq!(rig.find("B"), Some(b));
    rig.replace(switcher(body("C")), 50);
    let c = rig.find("C").unwrap();
    rig.frame(60);
    let values = rig.alphas();
    assert_eq!(values.len(), 3);
    for (actual, expected) in values.iter().zip([0.4, 0.4, 0.1]) {
        assert!((*actual - expected).abs() < 0.01, "{values:?}");
    }
    assert_eq!(
        [rig.find("A"), rig.find("B"), rig.find("C")],
        [Some(a), Some(b), Some(c)]
    );
    rig.frame(170);
    rig.frame(186);
    assert_eq!(
        [rig.find("A"), rig.find("B"), rig.find("C")],
        [None, None, Some(c)]
    );
    assert_eq!(rig.alphas(), [1.]);
}

#[test]
fn replacing_unkeyed_text_with_text_updates_content_without_a_fade() {
    let scene =
        |label| Directionality::new(TextDirection::Rtl, switcher(Text::new(label).into())).into();
    let has = |rig: &Rig, label| {
        rig.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    let mut rig = Rig::new(scene("1"));
    rig.frame(10);
    assert_eq!(rig.alphas(), [1.]);
    assert!(has(&rig, "1") && !has(&rig, "2"));
    rig.replace(scene("2"), 10);
    rig.frame(30);
    assert_eq!(rig.alphas(), [1.]);
    assert!(!has(&rig, "1") && has(&rig, "2"));
}

#[test]
fn the_custom_layout_builder_controls_real_column_child_placement() {
    let observed = Rc::new(RefCell::new(Vec::new()));
    let seen = observed.clone();
    let view = AnimatedSwitcher::new(DURATION, Some(SizedBox::square(50.).into())).layout_builder(
        move |current, mut previous| {
            seen.borrow_mut().push((current.is_some(), previous.len()));
            previous.extend(current);
            Widget::from(Column::new(previous)).with_key("returned-custom-column")
        },
    );
    let rig = Rig::new(view.into());
    assert!(observed.borrow().iter().all(|sample| *sample == (true, 0)));
    let root = rig.find("returned-custom-column").unwrap();
    let tree = rig.runtime.tree();
    assert_eq!(tree.children(root).unwrap().len(), 1);
    let render = tree.render_id(root).unwrap();
    assert!(matches!(
        tree.render_object_kind(render),
        Some(RenderKind::Flex { flex, .. }) if flex.direction == incular_config::Axis::Vertical
    ));
    assert_eq!(rig.alphas(), [1.]);
}

#[test]
fn replacing_an_animation_valued_builder_changes_every_live_transition() {
    use incular_widgets::{AnimatedBuilder, Transform, internal::Key};

    let seen = Rc::new(RefCell::new(Vec::<Option<Key>>::new()));
    let descriptor = |key: Option<&str>, color, scaled| {
        let body = Widget::box_(Size::new(100., 100.), color);
        let body = key.map_or_else(|| body.clone(), |key| body.clone().with_key(key));
        let seen = seen.clone();
        let view =
            AnimatedSwitcher::new(DURATION, Some(body)).layout_builder(move |current, previous| {
                let children: Vec<_> = current.into_iter().chain(previous).collect();
                *seen.borrow_mut() = children.iter().map(|child| child.key().cloned()).collect();
                Widget::from(Column::new(children)).with_key("replacement-column")
            });
        if scaled {
            view.animated_transition_builder(|child, progress| {
                AnimatedBuilder::new(progress.clone(), move |_, child| {
                    Transform::scale(progress.value(), child.unwrap()).into()
                })
                .child(child)
                .into()
            })
            .into()
        } else {
            view.into()
        }
    };
    let mut rig = Rig::new(descriptor(Some("A"), Color::rgba(255, 0, 0, 255), false));
    rig.frame(10);
    rig.replace(
        descriptor(Some("B"), Color::rgba(0, 255, 0, 255), false),
        10,
    );
    rig.frame(20);
    rig.replace(
        descriptor(Some("C"), Color::rgba(0, 0, 255, 255), false),
        20,
    );
    rig.frame(30);
    let before = seen.borrow().clone();
    assert_eq!(before.len(), 3);
    assert!(before.iter().all(Option::is_some));
    assert_eq!(rig.alphas().len(), 3);

    rig.replace(descriptor(None, Color::TRANSPARENT, true), 30);
    rig.frame(40);
    let after = seen.borrow().clone();
    assert!(after.iter().all(Option::is_some));
    assert_eq!(after.len(), 3);
    assert!(rig.alphas().is_empty());
    let tree = rig.runtime.tree();
    let column = rig.find("replacement-column").unwrap();
    for &entry in tree.children(column).unwrap() {
        let mut pending = vec![entry];
        let mut scales = 0;
        while let Some(element) = pending.pop() {
            if matches!(
                tree.render_id(element)
                    .and_then(|id| tree.render_object_kind(id)),
                Some(RenderKind::Transform { .. })
            ) {
                scales += 1;
            }
            if let Some(children) = tree.children(element) {
                pending.extend(children.iter().copied());
            }
        }
        assert_eq!(scales, 1, "every keyed wrapper has its own live scale");
    }
}

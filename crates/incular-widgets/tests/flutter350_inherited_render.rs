use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{Brush, ClipCoverage, PaintCommand, Path};
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, Builder, ContinuousRectangleBorder,
    PhysicalShape, RoundedRectangleBorder, ShapeBorder, SizedBox, StateSetter, StatefulBuilder,
    Widget,
    internal::{Key, WidgetTree},
};

const SIZE: Size = Size {
    width: 100.,
    height: 80.,
};
const BLUE: Color = Color::rgba(0, 0, 255, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    White,
    Beveled,
    HardEdge,
    Elevated,
}

impl Theme {
    fn path(self) -> Path {
        let bounds = Rect::from_origin_size(Offset::ZERO, SIZE);
        match self {
            Self::Beveled => {
                BeveledRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(20.))
                    .outer_path(bounds)
            }
            Self::Elevated => {
                ContinuousRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(8.))
                    .outer_path(bounds)
            }
            _ => RoundedRectangleBorder::default().outer_path(bounds),
        }
    }

    fn physical(self) -> PhysicalShape {
        let base = PhysicalShape::new(self.path(), Color::WHITE, SizedBox::expand())
            .clip_behavior(Clip::AntiAlias);
        match self {
            Self::HardEdge => base.clip_behavior(Clip::HardEdge),
            Self::Elevated => base
                .elevation(5.)
                .shadow_color(BLUE)
                .clip_behavior(Clip::AntiAliasWithSaveLayer),
            _ => base,
        }
    }
}

#[test]
fn inherited_theme_changes_reach_the_same_physical_surface_and_its_display_list() {
    let phase = Rc::new(Cell::new(Theme::White));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let key = Key::from("theme-physical-surface");
    let themed: Widget = Builder::new({
        let key = key.clone();
        move |context| {
            let theme = context.depend_on::<Theme>().unwrap();
            Widget::from(theme.physical()).with_key(key.clone())
        }
    })
    .into();
    let owner = StatefulBuilder::new({
        let setter = setter.clone();
        let phase = phase.clone();
        move |_, set| {
            setter.replace(Some(set));
            Widget::environment_scope_with_notification(phase.get(), themed.clone(), |old, new| {
                old != new
            })
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(owner.into()).unwrap();
    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let mut original = None;

    for (theme, coverage, isolated) in [
        (Theme::White, ClipCoverage::AntiAlias, false),
        (Theme::Beveled, ClipCoverage::AntiAlias, false),
        (Theme::HardEdge, ClipCoverage::HardEdge, false),
        (Theme::Elevated, ClipCoverage::AntiAliasWithSaveLayer, true),
    ] {
        if theme != Theme::White {
            let set = setter.borrow().clone().unwrap();
            assert!(set.set_state(|| phase.set(theme)));
        }
        tree.layout(bounds).unwrap();
        tree.update_compositor(now).unwrap();
        let element = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(
            *original.get_or_insert((element, render)),
            (element, render)
        );

        let display = tree.paint().expanded();
        let expected = theme.path();
        let fills: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::FillPath { path, brush, .. } => Some((path.as_ref(), brush)),
                _ => None,
            })
            .collect();
        assert_eq!(fills, [(&expected, &Brush::Solid(Color::WHITE))]);
        let clips: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushClipPath {
                    path,
                    coverage,
                    isolation,
                    ..
                } => Some((path.as_ref(), *coverage, isolation.is_some())),
                _ => None,
            })
            .collect();
        assert_eq!(clips, [(&expected, coverage, isolated)]);
        let shadows: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushDropShadow { shadow, .. } => Some(shadow),
                _ => None,
            })
            .collect();
        if theme == Theme::Elevated {
            assert_eq!(shadows.len(), 1);
            assert_eq!(shadows[0].color, BLUE);
            assert!(shadows[0].shadow_only);
            let commands = display.commands();
            let mask = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::FillPath { .. }))
                .unwrap();
            let clip = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::PushClipPath { .. }))
                .unwrap();
            let shadow_group = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::PushDropShadow { .. }))
                .unwrap();
            let end_shadow_group = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::PopEffect))
                .unwrap();
            assert!(shadow_group < mask && mask < end_shadow_group && end_shadow_group < clip);
            let backing = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::HardEdgeRect { color, .. } if *color == Color::WHITE))
                .unwrap();
            let pop = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::PopClip))
                .unwrap();
            assert!(clip < backing && backing < pop);
            assert_eq!(shadows[0].offset, Offset::new(0., 5. * 0.18));
            assert_eq!((shadows[0].sigma_x, shadows[0].sigma_y), (2.75, 2.75));
        } else {
            assert!(shadows.is_empty());
        }
    }
}

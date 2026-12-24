//! Flutter's `_RenderBadge` and `_BadgeDefaultsM3`: a 16 px high label that
//! starts 12 px before the end of its child, centered 4 px below its top.

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_material::{Badge, FloatingActionButton};
use incular_rendering::PaintCommand;
use incular_widgets::{Center, Directionality, SizedBox, Text, Widget, internal::WidgetTree};

fn painted(direction: TextDirection, child: impl Into<Widget>) -> Vec<PaintCommand> {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(direction, child).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    tree.paint().expanded().commands().to_vec()
}

fn label(direction: TextDirection) -> Rect {
    let badge = Badge::new("3").child(SizedBox::square(40.));
    let mut offsets = vec![Offset::ZERO];
    for command in painted(direction, Center::new(badge)) {
        let offset = offsets.last().copied().unwrap_or_default();
        match command {
            PaintCommand::PushTransform { transform } => {
                offsets.push(offset + transform.translation_offset());
            }
            PaintCommand::PopTransform => {
                offsets.pop();
            }
            PaintCommand::RRect { rrect, .. } => {
                return Rect::from_origin_size(rrect.rect.origin + offset, rrect.rect.size);
            }
            _ => {}
        }
    }
    panic!("the badge paints its surface");
}

#[test]
fn a_label_starts_near_the_end_corner_of_its_child() {
    // The child covers (80, 30) to (120, 70).
    let ltr = label(TextDirection::Ltr);
    assert_eq!(ltr.origin, Offset::new(108., 26.));
    assert_eq!(ltr.size, Size::new(16., 16.));
    let rtl = label(TextDirection::Rtl);
    assert_eq!(rtl.origin, Offset::new(76., 26.));
}

#[test]
fn a_small_floating_button_leaves_room_for_its_child() {
    let button = FloatingActionButton::small(Text::new("+"));
    let commands = painted(TextDirection::Ltr, Center::new(button));
    let clips = commands.iter().filter_map(|command| match command {
        PaintCommand::PushClip { rect, .. } => Some(rect.size.width),
        _ => None,
    });
    assert!(clips.into_iter().all(|width| width >= 24.), "{commands:?}");
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
    );
}

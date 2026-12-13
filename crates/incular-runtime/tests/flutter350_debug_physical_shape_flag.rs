//! Flutter's legacy diagnostic does not suppress actual physical effects.
#![cfg(debug_assertions)]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    BorderSide, BoxShape, OvalBorder, PhysicalModel, PhysicalShape, ShapeBorder, Widget,
};

#[test]
fn legacy_physical_layer_switch_leaves_real_shadows_and_clips_intact() {
    let size = Size::new(40., 40.);
    let constraints = Constraints::tight(size);
    let scene = |custom| -> Widget {
        let child = Widget::box_(size, Color::rgba(255, 0, 0, 255));
        let surface = Color::rgba(0, 0, 255, 255);
        if custom {
            let rect = Rect::from_origin_size(Offset::ZERO, size);
            let outline = OvalBorder::new(BorderSide::NONE).outer_path(rect);
            PhysicalShape::new(outline, surface, child)
                .elevation(8.)
                .clip_behavior(Clip::AntiAlias)
                .into()
        } else {
            PhysicalModel::new(surface, child)
                .shape(BoxShape::Circle)
                .elevation(8.)
                .clip_behavior(Clip::AntiAlias)
                .into()
        }
    };
    for custom in [false, true] {
        let mut runtime = Runtime::new(scene(custom)).unwrap();
        let other = Runtime::new(scene(custom)).unwrap();
        let (normal, _) = runtime.run_frame(constraints).unwrap();
        assert!(!runtime.debug_disable_physical_shape_layers() && !runtime.frame_requested());
        assert!(normal.commands().iter().any(|command| matches!(
            command, PaintCommand::PushDropShadow { shadow, .. } if shadow.color.alpha > 0
        )));
        assert!(normal.commands().iter().any(|command| matches!(
            command,
            PaintCommand::PushClipOval { .. } | PaintCommand::PushClipPath { .. }
        )));
        for disabled in [true, false] {
            runtime.set_debug_disable_physical_shape_layers(disabled);
            assert_eq!(runtime.debug_disable_physical_shape_layers(), disabled);
            assert!(runtime.frame_requested());
            assert!(!other.debug_disable_physical_shape_layers());
            let (paint, stats) = runtime.run_frame(constraints).unwrap();
            assert_eq!(normal.commands(), paint.commands());
            assert_eq!(
                (
                    stats.laid_out_render_objects,
                    stats.repainted_render_objects
                ),
                (0, 0)
            );

            runtime.set_debug_disable_physical_shape_layers(disabled);
            assert!(!runtime.frame_requested());
        }
    }
}

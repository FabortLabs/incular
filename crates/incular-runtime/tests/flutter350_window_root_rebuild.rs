//! A declarative window's user widget can change without replacing the window.

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowId, WindowOptions};
use incular_rendering::PaintCommand;
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_widgets::{Center, ColoredBox, SizedBox, Widget};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn surface(centered: bool) -> Widget {
    if centered {
        Center::new(ColoredBox::new(BLUE, SizedBox::square(20.))).into()
    } else {
        ColoredBox::empty(RED).into()
    }
}

fn verify(app: &mut Application, id: WindowId, centered: &Signal<bool>, inventory: &[WindowId]) {
    for (index, expected) in [false, true, false].into_iter().enumerate() {
        centered.set(expected);
        let (display, _) = app
            .run_window_frame_at(id, Constraints::tight(Size::new(100., 80.)), Instant::now())
            .unwrap()
            .unwrap();
        let (tone, extent) = if expected {
            (BLUE, Size::new(20., 20.))
        } else {
            (RED, Size::new(100., 80.))
        };
        assert!(display.expanded().commands().iter().any(|op| matches!(
            op,
            PaintCommand::Rect { rect, color } | PaintCommand::HardEdgeRect { rect, color }
            if *color == tone && rect.size == extent
        )));
        assert_eq!(app.active_window_ids(), inventory);

        let commands = app.take_native_window_commands();
        if index > 0 {
            assert!(
                !commands
                    .iter()
                    .any(|command| matches!(command, NativeWindowCommand::Create { .. }))
            );
        }
    }
}

#[test]
fn primary_declarative_window_accepts_a_different_root_widget_type() {
    let centered = Signal::new(false);
    let mut app = Application::new({
        let centered = centered.clone();
        move |_| surface(centered.get())
    })
    .unwrap();
    let id = app.primary_window();
    verify(&mut app, id, &centered, &[id]);
}

#[test]
fn an_explicit_declarative_window_accepts_the_same_type_changes() {
    let centered = Signal::new(false);
    let mut app = Application::new(|_| surface(false)).unwrap();
    let primary = app.primary_window();
    let secondary = app
        .open_window_with(WindowOptions::default(), {
            let centered = centered.clone();
            move |_| surface(centered.get())
        })
        .unwrap()
        .id();
    verify(&mut app, secondary, &centered, &[primary, secondary]);
}

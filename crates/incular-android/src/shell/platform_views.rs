//! The native views of `AndroidView` widgets. Kotlin's `PlatformViewHost`
//! owns them; the runtime's commands cross as calls.

use super::{AndroidShell, java, with_shell};
use incular_config::TextDirection;
use incular_core::{PointerPhase, Rect};
use incular_platform::{
    PlatformEvent, PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewCreationError, PlatformViewHostEvent, PlatformViewId,
};
use java::Arg;
use jni_sys::{JNIEnv, jclass, jint, jlong};

/// What the runtime wants done, with the pixels per logical pixel to do it in.
#[derive(Default)]
pub(super) struct Commands {
    commands: Vec<PlatformViewCommand>,
    /// Views a screen reader may no longer enter.
    closed: Vec<u64>,
    density: f32,
}

impl Commands {
    pub(super) fn take(shell: &mut AndroidShell) -> Self {
        Self {
            commands: shell.engine.take_platform_view_commands(),
            closed: shell.accessibility.take_closed_platform_views(),
            density: shell.density,
        }
    }

    pub(super) fn apply(&self) {
        for command in &self.commands {
            self.carry_out(command);
        }
        for id in &self.closed {
            java::call_void(
                c"closePlatformViewToReaders",
                c"(J)V",
                &[Arg::Long(id.cast_signed())],
            );
        }
    }

    fn carry_out(&self, command: &PlatformViewCommand) {
        let id = command.id();
        let view = Arg::Long(id.0.cast_signed());
        match command {
            PlatformViewCommand::Create {
                view_type,
                creation_params,
                layout_direction,
                ..
            } => {
                let failure = java::call_string(
                    c"createPlatformView",
                    c"(JLjava/lang/String;[BI)Ljava/lang/String;",
                    &[
                        view,
                        Arg::Str(view_type),
                        Arg::Bytes(creation_params),
                        Arg::Int(direction(*layout_direction)),
                    ],
                );
                report(
                    failure.map_or(PlatformViewHostEvent::Created(id), |reason| {
                        PlatformViewHostEvent::CreationFailed(PlatformViewCreationError {
                            id,
                            error: PlatformOperationError::with_context(
                                PlatformOperationErrorKind::RejectedByPlatform,
                                reason,
                            ),
                        })
                    }),
                );
            }
            PlatformViewCommand::Place {
                bounds,
                visible_bounds,
                visible,
                ..
            } => {
                let [left, top, right, bottom] = self.pixels(*bounds);
                let shown = if *visible {
                    self.pixels(*visible_bounds)
                } else {
                    [0; 4]
                };
                java::call_void(
                    c"placePlatformView",
                    c"(JIIIIIIII)V",
                    &[
                        view,
                        Arg::Int(left),
                        Arg::Int(top),
                        Arg::Int(right),
                        Arg::Int(bottom),
                        Arg::Int(shown[0]),
                        Arg::Int(shown[1]),
                        Arg::Int(shown[2]),
                        Arg::Int(shown[3]),
                    ],
                );
            }
            // Hovering reaches the view directly, and has no number.
            PlatformViewCommand::Pointer { event, .. } => {
                let cancelled = event.phase == PointerPhase::Cancel;
                if event.embedder_id != 0 || cancelled {
                    java::call_void(
                        c"touchPlatformView",
                        c"(JJZ)V",
                        &[
                            view,
                            Arg::Long(event.embedder_id.cast_signed()),
                            Arg::Bool(cancelled),
                        ],
                    );
                }
            }
            PlatformViewCommand::RejectGesture { .. }
            | PlatformViewCommand::RejectCurrentDarwinGesture { .. } => {
                java::call_void(c"rejectPlatformViewGesture", c"(J)V", &[view]);
            }
            PlatformViewCommand::SetDirection {
                direction: layout, ..
            } => java::call_void(
                c"setPlatformViewDirection",
                c"(JI)V",
                &[view, Arg::Int(direction(*layout))],
            ),
            PlatformViewCommand::ClearFocus { .. } => {
                java::call_void(c"clearPlatformViewFocus", c"(J)V", &[view]);
            }
            PlatformViewCommand::Dispose { .. } => {
                java::call_void(c"disposePlatformView", c"(J)V", &[view]);
            }
            // The focused view already talks to the keyboard itself.
            PlatformViewCommand::SetTextInputClient { .. } => {}
        }
    }

    /// Edges in physical pixels, each rounded as Incular's own drawing is.
    fn pixels(&self, rect: Rect) -> [jint; 4] {
        let edge = |value: f32| (value * self.density).round() as jint;
        let Rect { origin, size } = rect;
        [
            edge(origin.x),
            edge(origin.y),
            edge(origin.x + size.width),
            edge(origin.y + size.height),
        ]
    }
}

/// `View.LAYOUT_DIRECTION_LTR` or `View.LAYOUT_DIRECTION_RTL`.
fn direction(direction: TextDirection) -> jint {
    jint::from(direction == TextDirection::Rtl)
}

fn report(event: PlatformViewHostEvent) {
    with_shell(|shell| {
        shell
            .engine
            .platform_event(PlatformEvent::PlatformView(event));
    });
}

pub(super) extern "system" fn native_focused(_env: *mut JNIEnv, _class: jclass, id: jlong) {
    report(PlatformViewHostEvent::Focused(PlatformViewId(
        id.cast_unsigned(),
    )));
}

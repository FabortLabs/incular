//! Reads the structure of a command list: where groups end, and what a group
//! needs from what lies below it.

use incular_rendering::{BlendMode, DisplayList, PaintCommand, PathCoverageBlend, expand_pictures};
use krilla::blend::BlendMode as PdfBlend;

pub(crate) type Commands<'a> = [&'a PaintCommand];

pub(crate) fn expand(list: &DisplayList) -> Vec<&PaintCommand> {
    expand_pictures(list.commands()).collect()
}

fn opens(command: &PaintCommand) -> bool {
    use PaintCommand as C;
    matches!(
        command,
        C::PushOpacity { .. }
            | C::PushCanvasLayer { .. }
            | C::PushCanvasFilterLayer { .. }
            | C::PushBlur { .. }
            | C::PushMorphology { .. }
            | C::PushViewportStretch { .. }
            | C::PushDropShadow { .. }
            | C::PushColorFilter { .. }
            | C::PushImageColorFilter { .. }
            | C::PushImageOpacity { .. }
            | C::PushBlend { .. }
            | C::PushShaderMask { .. }
            | C::PushBackdropFilter { .. }
            | C::PushMatrixFilter { .. }
            | C::PushProjectiveTransform { .. }
    )
}

/// The index of the command that closes the group opened at `start`, or the
/// end of an unbalanced recording.
pub(crate) fn end_of(commands: &Commands, start: usize) -> usize {
    let mut depth = 0_usize;
    for (index, command) in commands.iter().enumerate().skip(start) {
        if opens(command) {
            depth += 1;
        } else if matches!(command, PaintCommand::PopOpacity | PaintCommand::PopEffect) {
            depth -= 1;
            if depth == 0 {
                return index;
            }
        }
    }
    commands.len()
}

/// The commands inside the group opened at `start`, which ends at `end`.
pub(crate) fn inside<'s, 'c>(
    commands: &'s Commands<'c>,
    start: usize,
    end: usize,
) -> &'s Commands<'c> {
    &commands[start + 1..end.max(start + 1)]
}

/// PDF's name for a blend mode. It has none for the modes that keep or erase
/// what is below by its coverage.
pub(crate) const fn pdf_blend(mode: BlendMode) -> Option<PdfBlend> {
    Some(match mode {
        BlendMode::SrcOver => PdfBlend::Normal,
        BlendMode::Multiply => PdfBlend::Multiply,
        BlendMode::Screen => PdfBlend::Screen,
        BlendMode::Overlay => PdfBlend::Overlay,
        BlendMode::Darken => PdfBlend::Darken,
        BlendMode::Lighten => PdfBlend::Lighten,
        BlendMode::ColorDodge => PdfBlend::ColorDodge,
        BlendMode::ColorBurn => PdfBlend::ColorBurn,
        BlendMode::HardLight => PdfBlend::HardLight,
        BlendMode::SoftLight => PdfBlend::SoftLight,
        BlendMode::Difference => PdfBlend::Difference,
        BlendMode::Exclusion => PdfBlend::Exclusion,
        BlendMode::Hue => PdfBlend::Hue,
        BlendMode::Saturation => PdfBlend::Saturation,
        BlendMode::Color => PdfBlend::Color,
        BlendMode::Luminosity => PdfBlend::Luminosity,
        _ => return None,
    })
}

fn unknown(mode: BlendMode) -> bool {
    mode != BlendMode::Dst && pdf_blend(mode).is_none()
}

/// Whether PDF can draw `command` only as a picture that includes what is
/// below it.
pub(crate) fn needs_backdrop(command: &PaintCommand) -> bool {
    use PaintCommand as C;
    match command {
        C::CanvasColor { color, blend_mode } => {
            unknown(*blend_mode) && !(*blend_mode == BlendMode::Src && color.alpha == u8::MAX)
        }
        C::CanvasShader { blend_mode, .. } => unknown(*blend_mode),
        C::FilteredPath { blend, .. } => *blend != PathCoverageBlend::SourceOver,
        C::ClearGlyphRun { .. } => true,
        C::PushCanvasLayer { paint, .. } => unknown(paint.blend_mode),
        C::PushBlend { mode, .. } => unknown(*mode),
        C::PushBackdropFilter {
            effect, enabled, ..
        } => effect.is_active(*enabled),
        _ => false,
    }
}

/// Groups whose content is drawn straight onto what is below them.
fn is_transparent(command: &PaintCommand) -> bool {
    use PaintCommand as C;
    matches!(
        command,
        C::PushImageColorFilter { .. }
            | C::PushImageOpacity { .. }
            | C::PushViewportStretch { .. }
            | C::PushBackdropFilter { .. }
    )
}

/// Whether some command of this group [`needs_backdrop`]: it then sees what
/// the group drew before it, which a PDF cannot read back.
pub(crate) fn reads_backdrop(commands: &Commands) -> bool {
    let mut index = 0;
    while let Some(command) = commands.get(index) {
        if needs_backdrop(command) {
            return true;
        }
        index = if opens(command) && !is_transparent(command) {
            end_of(commands, index) + 1
        } else {
            index + 1
        };
    }
    false
}

/// Whether a filter over the group may be applied to each of its colors
/// instead, which leaves text and shapes as they are.
pub(crate) fn filters_by_color(commands: &Commands) -> bool {
    use PaintCommand as C;
    !commands.iter().any(|command| {
        needs_backdrop(command)
            || match command {
                C::CanvasShader { blend_mode, .. } | C::CanvasColor { blend_mode, .. } => {
                    *blend_mode != BlendMode::SrcOver
                }
                C::PushBlend { mode, .. } => *mode != BlendMode::SrcOver,
                C::PushCanvasLayer { paint, .. } => {
                    paint.blend_mode != BlendMode::SrcOver || paint.color_filter.is_some()
                }
                C::PushShaderMask { .. } => true,
                _ => false,
            }
    })
}

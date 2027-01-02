use super::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectangleInstance {
    pub rect: Rect,
    pub color: Color,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RectangleBatch {
    instances: Vec<RectangleInstance>,
}
impl RectangleBatch {
    #[must_use]
    pub fn instances(&self) -> &[RectangleInstance] {
        &self.instances
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }
}
/// Rectangle-only compatibility inspection. Actual rendering uses an ordered
/// mixed rectangle/glyph stream and never globally sorts by pipeline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchPlan {
    batches: Vec<RectangleBatch>,
}
impl BatchPlan {
    #[must_use]
    pub fn lower(list: &DisplayList) -> Self {
        let mut batches = Vec::new();
        let mut current = RectangleBatch::default();
        let mut transforms = vec![Transform::IDENTITY];
        for command in incular_rendering::expand_pictures(list.commands()) {
            match command {
                // `expand_pictures` yields each shared picture's commands.
                PaintCommand::Picture { .. } => {}
                PaintCommand::Rect { rect, color }
                | PaintCommand::CanvasRect { rect, color }
                | PaintCommand::HardEdgeRect { rect, color } => {
                    current.instances.push(RectangleInstance {
                        rect: transforms
                            .last()
                            .expect("transform stack")
                            .transform_rect_bbox(*rect),
                        color: *color,
                    })
                }
                PaintCommand::PushTransform {
                    transform: local_transform,
                } => transforms.push(
                    transforms
                        .last()
                        .expect("transform stack")
                        .then(*local_transform),
                ),
                PaintCommand::PopTransform => {
                    if transforms.len() > 1 {
                        transforms.pop();
                    }
                }
                PaintCommand::Image { .. }
                | PaintCommand::CanvasColor { .. }
                | PaintCommand::CanvasShader { .. }
                | PaintCommand::TintedAtlasSprite { .. }
                | PaintCommand::LayerImage { .. }
                | PaintCommand::ExternalTexture { .. }
                | PaintCommand::ClipBacking { .. }
                | PaintCommand::PushSurfacePartition { .. }
                | PaintCommand::PushSlot { .. }
                | PaintCommand::PopSlot
                | PaintCommand::PopSurfacePartition
                | PaintCommand::RRect { .. }
                | PaintCommand::Border { .. }
                | PaintCommand::SolidVertices { .. }
                | PaintCommand::ColoredVertices { .. }
                | PaintCommand::GradientVertices { .. }
                | PaintCommand::FillPath { .. }
                | PaintCommand::HardEdgePath { .. }
                | PaintCommand::FilteredPath { .. }
                | PaintCommand::StrokePath { .. }
                | PaintCommand::PushClip { .. }
                | PaintCommand::PushClipRectDifference { .. }
                | PaintCommand::PushClipRRect { .. }
                | PaintCommand::PushClipOval { .. }
                | PaintCommand::PushClipPath { .. }
                | PaintCommand::PopClip
                | PaintCommand::GlyphRun { .. }
                | PaintCommand::ClearGlyphRun { .. }
                | PaintCommand::PushOpacity { .. }
                | PaintCommand::PopOpacity
                | PaintCommand::PushBlur { .. }
                | PaintCommand::PushMorphology { .. }
                | PaintCommand::PushViewportStretch { .. }
                | PaintCommand::PushDropShadow { .. }
                | PaintCommand::PushColorFilter { .. }
                | PaintCommand::PushImageColorFilter { .. }
                | PaintCommand::PushImageOpacity { .. }
                | PaintCommand::PushCanvasLayer { .. }
                | PaintCommand::PushCanvasFilterLayer { .. }
                | PaintCommand::PushBlend { .. }
                | PaintCommand::PushShaderMask { .. }
                | PaintCommand::PushBackdropFilter { .. }
                | PaintCommand::PushMatrixFilter { .. }
                | PaintCommand::PushProjectiveTransform { .. }
                | PaintCommand::PopEffect => {
                    if !current.is_empty() {
                        batches.push(std::mem::take(&mut current));
                    }
                }
            }
        }
        if !current.is_empty() {
            batches.push(current);
        }
        Self { batches }
    }
    #[must_use]
    pub fn batches(&self) -> &[RectangleBatch] {
        &self.batches
    }
    #[must_use]
    pub fn rectangle_count(&self) -> usize {
        self.batches.iter().map(|batch| batch.instances.len()).sum()
    }
}

use incular_scroll::ScrollController;
use incular_widgets::{Sliver, Widget};

// Records the real sliver's layout; the wrapper does not choose geometry.
// The native adapter origin can be recovered from its mounted box and this
// local child coordinate, even when it differs from the box paint origin.
#[derive(Clone, Copy, Debug)]
pub struct SliverSample {
    pub constraints: incular_scroll::SliverConstraints,
    pub local_child: f32,
    pub placement: incular_widgets::internal::SliverChildPlacement,
    pub geometry: incular_scroll::SliverGeometry,
}

pub type SliverObservation = std::rc::Rc<std::cell::Cell<Option<SliverSample>>>;

struct ObservedSliver {
    child: Box<dyn Sliver>,
    observation: SliverObservation,
}

impl Sliver for ObservedSliver {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.child.build(controller)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: incular_config::Axis,
        reverse: bool,
    ) -> Box<dyn incular_widgets::internal::RenderSliver> {
        Box::new(ObservedRenderSliver {
            child: self.child.create_render_sliver(controller, axis, reverse),
            observation: self.observation.clone(),
        })
    }
}

struct ObservedRenderSliver {
    child: Box<dyn incular_widgets::internal::RenderSliver>,
    observation: SliverObservation,
}

impl incular_widgets::internal::RenderSliver for ObservedRenderSliver {
    fn perform_layout(
        &mut self,
        constraints: incular_scroll::SliverConstraints,
    ) -> incular_widgets::internal::SliverLayout {
        let layout = self.child.perform_layout(constraints);
        self.observation
            .set(layout.children.first().map(|first| SliverSample {
                constraints,
                local_child: first.offset as f32,
                placement: first.placement,
                geometry: layout.geometry,
            }));
        layout
    }

    fn scroll_layout_dependency(&self) -> incular_widgets::internal::SliverScrollDependency {
        incular_widgets::internal::SliverScrollDependency::ScrollOffset
    }

    fn set_child_extent(
        &mut self,
        id: incular_widgets::internal::SliverChildId,
        extent: f32,
    ) -> bool {
        self.child.set_child_extent(id, extent)
    }
}

pub fn observed(child: impl Sliver + 'static) -> (Box<dyn Sliver>, SliverObservation) {
    let observation = SliverObservation::default();
    (
        Box::new(ObservedSliver {
            child: Box::new(child),
            observation: observation.clone(),
        }),
        observation,
    )
}

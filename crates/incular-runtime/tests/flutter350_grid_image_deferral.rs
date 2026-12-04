use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::Curve;
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_image::{ImageError, ImageHandle};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, GridView, Image, ImageConfiguration, ImageProvider, ImageStream,
    ScrollController, SizedBox, SliverGridDelegate, TextDirection,
};

#[derive(Clone, Debug)]
struct CellImage {
    pixel: ImageHandle,
    loads: Rc<Cell<usize>>,
}

impl PartialEq for CellImage {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.loads, &other.loads)
    }
}
impl Eq for CellImage {}

impl ImageProvider for CellImage {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        panic!("use the image provider's stream")
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.loads.set(self.loads.get() + 1);
        ImageStream::ready(self.pixel.clone())
    }
}

#[test]
fn a_three_column_grid_defers_fast_cells_until_the_driven_scroll_settles() {
    let controller = ScrollController::default();
    let created = Rc::new(RefCell::new(Vec::new()));
    let pixel = ImageHandle::from_rgba8(1, 1, vec![0x4a, 0x21, 0x06, 0xff]).unwrap();
    let grid = GridView::builder(1000, SliverGridDelegate::fixed_cross_axis_count(3), {
        let created = created.clone();
        move |index| {
            let loads = Rc::new(Cell::new(0));
            created.borrow_mut().push((index, loads.clone()));
            SizedBox::square(250.).child(
                Image::provider(CellImage {
                    pixel: pixel.clone(),
                    loads,
                })
                .semantic_label(index.to_string()),
            )
        }
    })
    .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, grid).into()).unwrap();
    let mut environment = runtime.environment();
    environment.physical_width = 2400;
    environment.physical_height = 1800;
    environment.scale_factor = 3.;
    runtime.set_environment(environment);
    let viewport = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(viewport, start).unwrap();
    let initial = std::mem::take(&mut *created.borrow_mut());
    assert_eq!(initial.len(), 12);
    assert!(initial.iter().all(|(_, loads)| loads.get() == 1));
    assert!(initial.iter().any(|(index, _)| *index == 5));

    assert!(controller.animate_to(30_000., Duration::from_secs(2), Curve::Linear));
    for frame in 0..20 {
        runtime
            .run_frame_at(viewport, start + Duration::from_millis(100 * (frame + 1)))
            .unwrap();
    }
    assert!(controller.activity_velocity() > 10_000.);
    assert!(created.borrow().len() > 100);
    assert!(created.borrow().iter().all(|(_, loads)| loads.get() == 0));

    for frame in 21..24 {
        runtime
            .run_frame_at(viewport, start + Duration::from_millis(100 * frame))
            .unwrap();
    }
    assert_eq!(controller.offset(), 30_000.);
    assert_eq!(controller.activity_velocity(), 0.);
    let (list, _) = runtime
        .run_frame_at(viewport, start + Duration::from_millis(2400))
        .unwrap();
    assert!(
        list.expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
                PaintCommand::Image { image, .. } if image.decoded().pixels()[0] == 0x4a
            ))
    );
    let after = created.borrow();
    let fetched: Vec<_> = after
        .iter()
        .filter_map(|(index, loads)| (loads.get() != 0).then_some(*index))
        .collect();
    assert_eq!(after.len(), 309);
    assert_eq!(fetched, (333..348).collect::<Vec<_>>());
    assert!(
        after
            .iter()
            .filter(|(_, loads)| loads.get() != 0)
            .all(|(_, loads)| loads.get() == 1)
    );
}

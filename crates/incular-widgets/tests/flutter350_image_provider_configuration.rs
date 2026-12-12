use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageError, ImageHandle};
use incular_rendering::PaintCommand;
use incular_widgets::{
    GlobalKey, Image, ImageConfiguration, ImageProvider, ImageStream, MediaQuery, MediaQueryData,
    SizedBox, Stack, Widget,
    internal::{Key, WidgetTree},
};

#[derive(Clone, Debug)]
struct Provider {
    keyed_by_configuration: bool,
    resolutions: Rc<RefCell<Vec<f64>>>,
}

impl PartialEq for Provider {
    fn eq(&self, other: &Self) -> bool {
        self.keyed_by_configuration == other.keyed_by_configuration
            && Rc::ptr_eq(&self.resolutions, &other.resolutions)
    }
}
impl Eq for Provider {}

impl ImageProvider for Provider {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        panic!("mount the configured provider")
    }

    fn configuration_key_eq(
        &self,
        first: &ImageConfiguration,
        second: &ImageConfiguration,
    ) -> bool {
        !self.keyed_by_configuration || first == second
    }

    fn resolve(&self, configuration: &ImageConfiguration) -> ImageStream {
        let density = configuration.target_device_pixel_ratio().unwrap();
        self.resolutions.borrow_mut().push(density);
        ImageStream::ready(ImageHandle::from_rgba8(1, 1, vec![density as u8, 0, 0, 255]).unwrap())
    }
}

fn media(key: GlobalKey, density: f64, child: Widget) -> Widget {
    Widget::from(MediaQuery::new(
        MediaQueryData {
            scale_factor: density,
            ..Default::default()
        },
        child,
    ))
    .with_key(key)
}

fn paint_density(tree: &mut WidgetTree) -> u8 {
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    let list = tree.paint().expanded();
    let mut pixels = list.commands().iter().filter_map(|command| match command {
        PaintCommand::Image { image, .. } => Some(image.decoded().pixels()[0]),
        _ => None,
    });
    let result = pixels.next().expect("mounted provider image");
    assert!(pixels.next().is_none());
    result
}

fn compare(keyed_by_configuration: bool, nested_reorder: bool) {
    let resolutions = Rc::new(RefCell::new(Vec::new()));
    let provider = Provider {
        keyed_by_configuration,
        resolutions: resolutions.clone(),
    };
    let (outer, inner, image_key) = (GlobalKey::new(), GlobalKey::new(), GlobalKey::new());
    let image = || {
        Widget::from(Image::provider(provider.clone()).exclude_from_semantics(true))
            .with_key(image_key)
    };
    let empty = || Widget::from(SizedBox::new());
    let scene = |move_image| -> Widget {
        if nested_reorder {
            let widget = if move_image {
                media(inner, 5., media(outer, 10., image()))
            } else {
                media(outer, 10., media(inner, 5., image()))
            };
            Stack::new([widget]).into()
        } else if move_image {
            Stack::new([media(inner, 5., empty()), media(outer, 10., image())]).into()
        } else {
            Stack::new([media(inner, 5., image()), media(outer, 10., empty())]).into()
        }
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    assert_eq!(paint_density(&mut tree), 5);
    assert_eq!(*resolutions.borrow(), [5.]);
    let first = tree.element_with_key(&Key::Global(image_key)).unwrap();
    tree.update(root, scene(true)).unwrap();
    assert_eq!(
        paint_density(&mut tree),
        if keyed_by_configuration { 10 } else { 5 }
    );
    assert_eq!(tree.element_with_key(&Key::Global(image_key)), Some(first));
    if keyed_by_configuration {
        assert_eq!(*resolutions.borrow(), [5., 10.]);
    } else {
        assert_eq!(*resolutions.borrow(), [5.]);
    }
}

#[test]
fn a_configuration_key_resolves_again_when_inherited_scopes_exchange_places() {
    compare(true, true);
}

#[test]
fn a_configuration_key_resolves_again_when_the_image_moves_between_scopes() {
    compare(true, false);
}

#[test]
fn a_configuration_independent_key_keeps_its_pixels_when_scopes_exchange_places() {
    compare(false, true);
}

#[test]
fn a_configuration_independent_key_keeps_its_pixels_when_the_image_moves() {
    compare(false, false);
}

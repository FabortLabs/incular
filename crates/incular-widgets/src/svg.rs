//! The widget that shows SVG pictures.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    sync::Arc,
};

use incular_animation::scheduler::{Priority, schedule_async_task};
use incular_assets::{AssetBundle, AssetError};
use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, ClipOp, DisplayList};
use incular_svg::{SvgColors, SvgError, SvgPicture};

use crate::async_builders::UiFuture;
use crate::tree::RetainedState;
use crate::{
    AlignmentGeometry, AspectRatio, BoxFit, BuildContext, ConstrainedBox, CustomPaint,
    CustomPainter, DefaultAssetBundle, Directionality, IconTheme, Semantics, SizedBox, Widget,
};

/// Why an [`Svg`] shows no picture.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SvgLoadError {
    /// The asset could not be read.
    #[error(transparent)]
    Asset(#[from] AssetError),
    /// The text is not an SVG picture.
    #[error(transparent)]
    Picture(#[from] SvgError),
}

type ErrorBuilder = Rc<dyn for<'a> Fn(&BuildContext<'a>, &SvgLoadError) -> Widget>;
type Loaded = Result<SvgPicture, SvgLoadError>;

#[derive(Clone)]
enum Source {
    Picture(Loaded),
    Asset(Rc<str>),
}

/// Shows an SVG picture, sharp at any size.
///
/// ```
/// use incular_widgets::Svg;
///
/// let plus = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor">
///     <path d="M5 12h14M12 5v14"/>
/// </svg>"#;
/// // In an app, `Svg::text(include_str!("plus.svg"))` or `Svg::asset(..)`.
/// let icon = Svg::text(plus).size(18.).label("Add");
/// ```
///
/// It takes the size the file asks for, less where there isn't room, and
/// keeps its proportions. Set one side and the other follows; set both and
/// [`Self::fit`] places the picture in that box.
///
/// `currentColor` in the file is the color of the nearest [`IconTheme`], as
/// for [`Icon`](crate::Icon). The file's `<title>` describes the picture to
/// screen readers unless [`Self::label`] does.
#[derive(Clone)]
pub struct Svg {
    source: Source,
    width: Option<f32>,
    height: Option<f32>,
    fit: BoxFit,
    alignment: AlignmentGeometry,
    current_color: Option<Color>,
    tint: Option<Color>,
    match_text_direction: bool,
    label: Option<Cow<'static, str>>,
    placeholder: Option<Widget>,
    on_error: Option<ErrorBuilder>,
}

impl fmt::Debug for Svg {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = formatter.debug_struct("Svg");
        match &self.source {
            Source::Picture(picture) => debug.field("picture", picture),
            Source::Asset(name) => debug.field("asset", name),
        };
        debug
            .field("width", &self.width)
            .field("height", &self.height)
            .field("fit", &self.fit)
            .finish_non_exhaustive()
    }
}

impl Svg {
    /// Shows a picture that was read before.
    #[must_use]
    pub fn new(picture: SvgPicture) -> Self {
        Self::from_source(Source::Picture(Ok(picture)))
    }

    /// Shows the picture in the text of an SVG file, such as
    /// `include_str!("logo.svg")`. Widgets with the same text share it.
    #[must_use]
    pub fn text(text: &str) -> Self {
        let picture = SvgPicture::parse(text).map_err(SvgLoadError::Picture);
        Self::from_source(Source::Picture(picture))
    }

    /// Shows a file from the nearest [`DefaultAssetBundle`].
    #[must_use]
    pub fn asset(name: impl Into<Rc<str>>) -> Self {
        Self::from_source(Source::Asset(name.into()))
    }

    fn from_source(source: Source) -> Self {
        Self {
            source,
            width: None,
            height: None,
            fit: BoxFit::Contain,
            alignment: AlignmentGeometry::CENTER,
            current_color: None,
            tint: None,
            match_text_direction: false,
            label: None,
            placeholder: None,
            on_error: None,
        }
    }

    /// Sets the width, where [`f32::INFINITY`] fills the room there is. The
    /// height follows unless it is set too.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(side(width));
        self
    }

    /// Sets the height, where [`f32::INFINITY`] fills the room there is. The
    /// width follows unless it is set too.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(side(height));
        self
    }

    /// Sets both sides, as [`Icon::size`](crate::Icon::size) does.
    #[must_use]
    pub fn size(self, side: f32) -> Self {
        self.width(side).height(side)
    }

    /// How the picture fills its box. [`BoxFit::Contain`] by default.
    #[must_use]
    pub fn fit(mut self, fit: BoxFit) -> Self {
        self.fit = fit;
        self
    }

    /// Where the picture goes when it doesn't fill its box, or which part
    /// shows when it is larger. Centered by default.
    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    /// Sets `currentColor`, for this picture instead of the [`IconTheme`]'s.
    #[must_use]
    pub fn current_color(mut self, color: Color) -> Self {
        self.current_color = Some(color);
        self
    }

    /// Draws everything in this one color, for icons whose file has fixed
    /// colors. Parts stay as opaque as they are.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.tint = Some(color);
        self
    }

    /// Mirrors the picture in right-to-left text, for arrows and the like.
    #[must_use]
    pub fn match_text_direction(mut self, value: bool) -> Self {
        self.match_text_direction = value;
        self
    }

    /// Describes the picture to screen readers, instead of the file's
    /// `<title>`. Empty text hides it from them.
    #[must_use]
    pub fn label(mut self, label: impl Into<Cow<'static, str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Shows `widget` while an asset loads. An empty box of the set size is
    /// there otherwise.
    #[must_use]
    pub fn placeholder(mut self, widget: impl Into<Widget>) -> Self {
        self.placeholder = Some(widget.into());
        self
    }

    /// Shows what `builder` returns when there is no picture. Without it,
    /// debug builds show the error and release builds an empty box.
    #[must_use]
    pub fn on_error<W: Into<Widget>>(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, &SvgLoadError) -> W + 'static,
    ) -> Self {
        self.on_error = Some(Rc::new(move |context, error| {
            builder(context, error).into()
        }));
        self
    }

    fn build(&self, state: &SvgState, context: &BuildContext<'_>) -> Widget {
        let loaded = match &self.source {
            Source::Picture(picture) => Some(picture.clone()),
            Source::Asset(name) => state.load(name, context),
        };
        match loaded {
            Some(Ok(picture)) => self.show(picture, context),
            Some(Err(error)) => self.show_error(state, &error, context),
            None => self.placeholder.clone().unwrap_or_else(|| self.empty_box()),
        }
    }

    fn empty_box(&self) -> Widget {
        SizedBox::new()
            .width(self.width.unwrap_or(0.))
            .height(self.height.unwrap_or(0.))
            .into()
    }

    fn show_error(
        &self,
        state: &SvgState,
        error: &SvgLoadError,
        context: &BuildContext<'_>,
    ) -> Widget {
        if let Some(builder) = &self.on_error {
            return builder(context, error);
        }
        if cfg!(debug_assertions) {
            let is_new = state.reported.borrow().as_ref() != Some(error);
            if is_new {
                state.reported.replace(Some(error.clone()));
            }
            return crate::provider_image::debug_picture_failure(&error.to_string(), is_new);
        }
        self.empty_box()
    }

    fn show(&self, picture: SvgPicture, context: &BuildContext<'_>) -> Widget {
        let natural = picture.size();
        let ratio = natural.width / natural.height;
        let finite = |side: Option<f32>| side.filter(|side| side.is_finite());
        let size = match (finite(self.width), finite(self.height)) {
            (Some(width), Some(height)) => Size::new(width, height),
            (Some(width), None) => Size::new(width, width / ratio),
            (None, Some(height)) => Size::new(height * ratio, height),
            (None, None) => natural,
        };
        let label = match &self.label {
            Some(label) => label.to_string(),
            None => picture.title().unwrap_or_default().to_owned(),
        };
        let current = self.current_color.or_else(|| {
            // Pictures with colors of their own don't rebuild with the theme.
            let theme = picture
                .uses_current_color()
                .then(|| context.depend_on::<IconTheme>())??;
            let mut color = theme.icon_color().unwrap_or(Color::BLACK);
            color.alpha = (f32::from(color.alpha) * theme.icon_opacity()).round() as u8;
            Some(color)
        });
        let needs_direction =
            self.match_text_direction || !matches!(self.alignment, AlignmentGeometry::Physical(_));
        let direction = if needs_direction {
            Directionality::of(context)
        } else {
            TextDirection::Ltr
        };
        let painter = SvgPainter {
            picture,
            fit: self.fit,
            alignment: self.alignment.resolve(direction),
            mirrored: self.match_text_direction && direction == TextDirection::Rtl,
            colors: SvgColors {
                current: current.unwrap_or(Color::BLACK),
                tint: self.tint,
            },
        };
        let mut shown: Widget = CustomPaint::from_painter(size, painter).into();
        let fills = finite(self.width) != self.width || finite(self.height) != self.height;
        let has_both_sides = self.width.is_some() && self.height.is_some();
        if !has_both_sides && size.width > 0. && size.height > 0. {
            shown = AspectRatio::new(size.width / size.height, shown).into();
            if !fills {
                // As large as it asks for, and in proportion where it can't be.
                shown = ConstrainedBox::new(Constraints::loose(size), shown).into();
            }
        }
        if fills {
            let mut room = SizedBox::new();
            if let Some(width) = self.width {
                room = room.width(width);
            }
            if let Some(height) = self.height {
                room = room.height(height);
            }
            shown = room.child(shown).into();
        }
        if label.is_empty() {
            return shown;
        }
        Semantics::new(shown).label(label).image(true).into()
    }
}

impl From<Svg> for Widget {
    fn from(value: Svg) -> Self {
        Widget::mount_scoped_builder(
            |_| SvgState::default(),
            move |state, context| value.build(state, context),
        )
    }
}

impl From<SvgPicture> for Svg {
    fn from(picture: SvgPicture) -> Self {
        Self::new(picture)
    }
}

struct AssetLoad {
    name: Rc<str>,
    bundle: Arc<dyn AssetBundle>,
    picture: UiFuture<SvgPicture, SvgLoadError>,
}

#[derive(Default)]
struct SvgState {
    asset: RefCell<Option<AssetLoad>>,
    /// The error that debug builds reported last.
    reported: RefCell<Option<SvgLoadError>>,
}

impl RetainedState for SvgState {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl SvgState {
    /// The asset `name`, or `None` until it is there. Rebuilds then.
    fn load(&self, name: &Rc<str>, context: &BuildContext<'_>) -> Option<Loaded> {
        let bundle = DefaultAssetBundle::of(context);
        let mut asset = self.asset.borrow_mut();
        let same = asset
            .as_ref()
            .is_some_and(|load| load.name == *name && Arc::ptr_eq(&load.bundle, &bundle));
        if !same {
            *asset = Some(AssetLoad {
                name: name.clone(),
                picture: load(&bundle, name),
                bundle,
            });
        }
        asset.as_ref()?.picture.outcome()
    }
}

/// Reads an asset. A bundle in memory has it ready when this returns.
fn load(bundle: &Arc<dyn AssetBundle>, name: &str) -> UiFuture<SvgPicture, SvgLoadError> {
    let (send, mut receive) = futures_channel::oneshot::channel();
    bundle.load_async(
        name,
        Box::new(move |bytes| {
            // Nobody waits any more when the widget is gone.
            let _ = send.send(bytes);
        }),
    );
    let dropped = AssetError::Io {
        key: name.to_owned(),
        message: "the bundle dropped the request".to_owned(),
    };
    let read = |bytes: Result<Arc<[u8]>, AssetError>| Ok(SvgPicture::from_bytes(&bytes?)?);
    let (future, completer) = UiFuture::pending();
    let finish = move |loaded: Loaded| {
        match loaded {
            Ok(picture) => completer.complete(picture),
            Err(error) => completer.complete_error(error),
        };
    };
    match receive.try_recv() {
        Ok(Some(bytes)) => finish(read(bytes)),
        Err(_) => finish(Err(dropped.into())),
        Ok(None) => drop(schedule_async_task(
            move || async move {
                finish(read(receive.await.unwrap_or(Err(dropped))));
            },
            Priority::ANIMATION,
        )),
    }
    future
}

#[derive(Clone, PartialEq)]
struct SvgPainter {
    picture: SvgPicture,
    fit: BoxFit,
    alignment: Alignment,
    mirrored: bool,
    colors: SvgColors,
}

impl CustomPainter for SvgPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let natural = self.picture.size();
        let (x, y) = (size.width / natural.width, size.height / natural.height);
        let (x, y) = match self.fit {
            BoxFit::Fill => (x, y),
            BoxFit::Contain => (x.min(y), x.min(y)),
            BoxFit::Cover => (x.max(y), x.max(y)),
            BoxFit::FitWidth => (x, x),
            BoxFit::FitHeight => (y, y),
            BoxFit::None => (1., 1.),
            BoxFit::ScaleDown => (x.min(y).min(1.), x.min(y).min(1.)),
        };
        let Some(fitted) = Size::maybe_new(natural.width * x, natural.height * y)
            .filter(|fitted| fitted.width > 0. && fitted.height > 0.)
        else {
            return DisplayList::new();
        };
        let scale = prepared_scale(x.max(y));
        let picture = self.picture.draw(scale, self.colors);
        let origin = self.alignment.within(size, fitted);
        let (x, y) = (x / scale, y / scale);
        if !self.mirrored && origin == Offset::ZERO && (x, y) == (1., 1.) && fitted == size {
            return picture;
        }
        let mut canvas = Canvas::default();
        // Room for rounding: a picture that fits needs no clip.
        if fitted.width > size.width + 0.01 || fitted.height > size.height + 0.01 {
            canvas.save_clip_rect(
                Rect::from_origin_size(Offset::ZERO, size),
                ClipOp::Intersect,
                true,
            );
        }
        let place = if self.mirrored {
            // About the picture and not its box: the alignment is resolved
            // for the direction already.
            Transform::translation(Offset::new(origin.x + fitted.width, origin.y))
                .then(Transform::scale_non_uniform(-x, y))
        } else {
            Transform::translation(origin).then(Transform::scale_non_uniform(x, y))
        };
        canvas.save_transform(place);
        canvas.draw_picture(&picture);
        canvas.restore_to_count(1);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

/// A side somebody set: 0 for what is no length.
fn side(length: f32) -> f32 {
    if length == f32::INFINITY {
        length
    } else {
        incular_core::finite_non_negative(length)
    }
}

/// The scale to prepare curves for so that `scale` looks right: the next
/// half power of two. A picture that changes size, as in a resized window,
/// then keeps its meshes most of the time.
fn prepared_scale(scale: f32) -> f32 {
    let step = (scale.log2() * 2. - 1e-3).ceil();
    (step / 2.).exp2()
}

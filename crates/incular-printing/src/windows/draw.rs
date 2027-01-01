//! Draws pages with Windows' PDF reader, onto Direct2D.

use crate::layout::{Size, place};
use windows::{
    Data::Pdf::PdfPage,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct2D::{
                Common::{D2D_COLOR_F, D2D_RECT_F},
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_MULTI_THREADED,
                D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Image,
            },
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::Pdf::{IPdfRendererNative, PDF_RENDER_PARAMS, PdfCreateRenderer},
    },
    core::{Interface as _, Result},
};
use windows_numerics::Matrix3x2;

/// What draws pages, for a printer or a picture.
pub(crate) struct Printer {
    pub(crate) device: ID2D1Device,
    pub(crate) context: ID2D1DeviceContext,
    reader: IPdfRendererNative,
}

impl Printer {
    /// Draws without the graphics card. Pages for a printer are recorded, not
    /// painted, and a card that resets meanwhile would lose the job.
    pub(crate) fn new() -> Result<Self> {
        let mut direct3d = None;
        // SAFETY: `direct3d` lives through the call.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut direct3d),
                None,
                None,
            )?;
        }
        let direct3d: IDXGIDevice = direct3d.expect("set on success").cast()?;
        // SAFETY: plain constructors, over a live device.
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let device = factory.CreateDevice(&direct3d)?;
            Ok(Self {
                context: device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?,
                reader: PdfCreateRenderer(&direct3d)?,
                device,
            })
        }
    }

    /// Draws `page` onto `target`, which stands for the whole `paper`.
    pub(crate) fn draw(&self, page: &PdfPage, paper: Size, target: &ID2D1Image) -> Result<()> {
        // In the 96ths of an inch that Direct2D uses too.
        let size = page.Size()?;
        let size = Size {
            width: size.Width,
            height: size.Height,
        };
        let [m11, m12, m21, m22, dx, dy] = place(size, paper);
        let matrix = Matrix3x2 {
            M11: m11,
            M12: m12,
            M21: m21,
            M22: m22,
            M31: dx,
            M32: dy,
        };
        let options = PDF_RENDER_PARAMS {
            // All of the page, at its own size.
            SourceRect: D2D_RECT_F::default(),
            DestinationWidth: 0,
            DestinationHeight: 0,
            BackgroundColor: D2D_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            // Those colours are for the screen.
            IgnoreHighContrast: true,
        };
        // SAFETY: all objects are alive, and `EndDraw` follows whatever fails.
        unsafe {
            self.context.SetTarget(target);
            self.context.BeginDraw();
            self.context.SetTransform(&raw const matrix);
            let drawn = self.reader.RenderPageToDeviceContext(
                page,
                &self.context,
                Some(&raw const options),
            );
            let ended = self.context.EndDraw(None, None);
            self.context.SetTarget(None);
            drawn.and(ended)
        }
    }
}

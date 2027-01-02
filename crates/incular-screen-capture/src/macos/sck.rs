//! What this crate calls of ScreenCaptureKit, as its headers declare it.
//!
//! Incular apps also start on a macOS without ScreenCaptureKit, before 12.3.
//! `objc2-screen-capture-kit` links the framework, and the system would then
//! refuse to start the app, so it is loaded when it is first used.

#![allow(
    non_snake_case,
    clippy::missing_safety_doc,
    reason = "named as the framework's methods"
)]

use block2::DynBlock;
use dispatch2::DispatchQueue;
use objc2::{
    Encode, Encoding, RefEncode, extern_class, extern_methods, extern_protocol,
    rc::{Allocated, Retained},
    runtime::{AnyClass, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CFString, CGRect};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSError, NSInteger, NSString, NSUInteger};
use std::{ffi::CStr, sync::OnceLock};

/// `kCVPixelFormatType_32BGRA`.
pub(super) const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// `SCContentSharingPickerMode`: one window, one app or one display.
pub(super) const PICKER_MODES: NSUInteger = 1 | 1 << 2 | 1 << 4;

/// `SCFrameStatusComplete`.
pub(super) const COMPLETE: NSInteger = 0;

/// `SCStreamErrorCode`s.
pub(super) mod error {
    pub(in super::super) const USER_DECLINED: isize = -3801;
    pub(in super::super) const NO_CAPTURE_SOURCE: isize = -3815;
    pub(in super::super) const USER_STOPPED: isize = -3817;
    pub(in super::super) const SYSTEM_STOPPED: isize = -3821;
}

/// The keys of a frame's attachments.
pub(super) struct FrameKeys {
    pub(super) status: &'static NSString,
    /// Where the content lies in the picture, in points.
    pub(super) content_rect: &'static NSString,
    /// How much smaller than in reality the content is drawn.
    pub(super) content_scale: &'static NSString,
    /// Pixels in a point.
    pub(super) scale_factor: &'static NSString,
}

// SAFETY: constant strings.
unsafe impl Send for FrameKeys {}
// SAFETY: as above.
unsafe impl Sync for FrameKeys {}

/// Loads the framework. `None` before macOS 12.3. Its classes may be used only
/// after this has returned something.
pub(super) fn load() -> Option<&'static FrameKeys> {
    static KEYS: OnceLock<Option<FrameKeys>> = OnceLock::new();
    KEYS.get_or_init(|| {
        const PATH: &CStr =
            c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";
        // SAFETY: a framework of the system, which is never unloaded.
        let library = unsafe { libc::dlopen(PATH.as_ptr(), libc::RTLD_LAZY) };
        if library.is_null() {
            return None;
        }
        let key = |name: &CStr| {
            // SAFETY: the header declares each as a constant `NSString *`.
            unsafe {
                let place = libc::dlsym(library, name.as_ptr()).cast::<*const NSString>();
                place.as_ref()?.as_ref::<'static>()
            }
        };
        Some(FrameKeys {
            status: key(c"SCStreamFrameInfoStatus")?,
            content_rect: key(c"SCStreamFrameInfoContentRect")?,
            content_scale: key(c"SCStreamFrameInfoContentScale")?,
            scale_factor: key(c"SCStreamFrameInfoScaleFactor")?,
        })
    })
    .as_ref()
}

/// Whether the system has its own dialog, from macOS 14 on.
pub(super) fn has_picker() -> bool {
    load().is_some() && AnyClass::get(c"SCContentSharingPicker").is_some()
}

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SCStreamOutputType(NSInteger);

impl SCStreamOutputType {
    pub(super) const SCREEN: Self = Self(0);
}

// SAFETY: an `NS_ENUM` of this type.
unsafe impl Encode for SCStreamOutputType {
    const ENCODING: Encoding = NSInteger::ENCODING;
}

// SAFETY: as above.
unsafe impl RefEncode for SCStreamOutputType {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCDisplay;
);

impl SCDisplay {
    extern_methods!(
        #[unsafe(method(displayID))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn displayID(&self) -> u32;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCWindow;
);

impl SCWindow {
    extern_methods!(
        #[unsafe(method(windowID))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn windowID(&self) -> u32;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCShareableContent;
);

impl SCShareableContent {
    extern_methods!(
        #[unsafe(method(getShareableContentWithCompletionHandler:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn getShareableContentWithCompletionHandler(
            completion_handler: &DynBlock<dyn Fn(*mut SCShareableContent, *mut NSError)>,
        );

        #[unsafe(method(displays))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn displays(&self) -> Retained<NSArray<SCDisplay>>;

        #[unsafe(method(windows))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn windows(&self) -> Retained<NSArray<SCWindow>>;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCContentFilter;
);

impl SCContentFilter {
    extern_methods!(
        #[unsafe(method(initWithDisplay:excludingWindows:))]
        #[unsafe(method_family = init)]
        pub(super) unsafe fn initWithDisplay_excludingWindows(
            this: Allocated<Self>,
            display: &SCDisplay,
            excluded: &NSArray<SCWindow>,
        ) -> Retained<Self>;

        /// From macOS 14 on.
        #[unsafe(method(contentRect))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn contentRect(&self) -> CGRect;

        /// From macOS 14 on.
        #[unsafe(method(pointPixelScale))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn pointPixelScale(&self) -> f32;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCStreamConfiguration;
);

impl SCStreamConfiguration {
    extern_methods!(
        #[unsafe(method(new))]
        #[unsafe(method_family = new)]
        pub(super) unsafe fn new() -> Retained<Self>;

        #[unsafe(method(setWidth:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setWidth(&self, width: usize);

        #[unsafe(method(setHeight:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setHeight(&self, height: usize);

        #[unsafe(method(setMinimumFrameInterval:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setMinimumFrameInterval(&self, minimum_frame_interval: CMTime);

        #[unsafe(method(setPixelFormat:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setPixelFormat(&self, pixel_format: u32);

        #[unsafe(method(setColorSpaceName:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setColorSpaceName(&self, color_space_name: &CFString);

        #[unsafe(method(setShowsCursor:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setShowsCursor(&self, shows_cursor: bool);

        #[unsafe(method(setQueueDepth:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setQueueDepth(&self, queue_depth: NSInteger);
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCStream;
);

impl SCStream {
    extern_methods!(
        #[unsafe(method(initWithFilter:configuration:delegate:))]
        #[unsafe(method_family = init)]
        pub(super) unsafe fn initWithFilter_configuration_delegate(
            this: Allocated<Self>,
            content_filter: &SCContentFilter,
            stream_config: &SCStreamConfiguration,
            delegate: Option<&ProtocolObject<dyn SCStreamDelegate>>,
        ) -> Retained<Self>;

        #[unsafe(method(addStreamOutput:type:sampleHandlerQueue:error:_))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn addStreamOutput_type_sampleHandlerQueue_error(
            &self,
            output: &ProtocolObject<dyn SCStreamOutput>,
            r#type: SCStreamOutputType,
            sample_handler_queue: Option<&DispatchQueue>,
        ) -> Result<(), Retained<NSError>>;

        #[unsafe(method(updateContentFilter:completionHandler:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn updateContentFilter_completionHandler(
            &self,
            content_filter: &SCContentFilter,
            completion_handler: Option<&DynBlock<dyn Fn(*mut NSError)>>,
        );

        #[unsafe(method(updateConfiguration:completionHandler:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn updateConfiguration_completionHandler(
            &self,
            stream_config: &SCStreamConfiguration,
            completion_handler: Option<&DynBlock<dyn Fn(*mut NSError)>>,
        );

        #[unsafe(method(startCaptureWithCompletionHandler:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn startCaptureWithCompletionHandler(
            &self,
            completion_handler: Option<&DynBlock<dyn Fn(*mut NSError)>>,
        );

        #[unsafe(method(stopCaptureWithCompletionHandler:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn stopCaptureWithCompletionHandler(
            &self,
            completion_handler: Option<&DynBlock<dyn Fn(*mut NSError)>>,
        );
    );
}

extern_protocol!(
    pub(super) unsafe trait SCStreamOutput: NSObjectProtocol {
        #[optional]
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        #[unsafe(method_family = none)]
        unsafe fn stream_didOutputSampleBuffer_ofType(
            &self,
            stream: &SCStream,
            sample_buffer: &CMSampleBuffer,
            r#type: SCStreamOutputType,
        );
    }
);

extern_protocol!(
    pub(super) unsafe trait SCStreamDelegate: NSObjectProtocol {
        #[optional]
        #[unsafe(method(stream:didStopWithError:))]
        #[unsafe(method_family = none)]
        unsafe fn stream_didStopWithError(&self, stream: &SCStream, error: &NSError);
    }
);

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCContentSharingPickerConfiguration;
);

impl SCContentSharingPickerConfiguration {
    extern_methods!(
        #[unsafe(method(new))]
        #[unsafe(method_family = new)]
        pub(super) unsafe fn new() -> Retained<Self>;

        #[unsafe(method(setAllowedPickerModes:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setAllowedPickerModes(&self, allowed_picker_modes: NSUInteger);

        #[unsafe(method(setAllowsChangingSelectedContent:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setAllowsChangingSelectedContent(
            &self,
            allows_changing_selected_content: bool,
        );
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(super) struct SCContentSharingPicker;
);

impl SCContentSharingPicker {
    extern_methods!(
        #[unsafe(method(sharedPicker))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn sharedPicker() -> Retained<Self>;

        #[unsafe(method(setDefaultConfiguration:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setDefaultConfiguration(
            &self,
            default_configuration: &SCContentSharingPickerConfiguration,
        );

        #[unsafe(method(setActive:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn setActive(&self, active: bool);

        #[unsafe(method(addObserver:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn addObserver(
            &self,
            observer: &ProtocolObject<dyn SCContentSharingPickerObserver>,
        );

        #[unsafe(method(removeObserver:))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn removeObserver(
            &self,
            observer: &ProtocolObject<dyn SCContentSharingPickerObserver>,
        );

        #[unsafe(method(present))]
        #[unsafe(method_family = none)]
        pub(super) unsafe fn present(&self);
    );
}

extern_protocol!(
    pub(super) unsafe trait SCContentSharingPickerObserver: NSObjectProtocol {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        #[unsafe(method_family = none)]
        unsafe fn contentSharingPicker_didCancelForStream(
            &self,
            picker: &SCContentSharingPicker,
            stream: Option<&SCStream>,
        );

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        #[unsafe(method_family = none)]
        unsafe fn contentSharingPicker_didUpdateWithFilter_forStream(
            &self,
            picker: &SCContentSharingPicker,
            filter: &SCContentFilter,
            stream: Option<&SCStream>,
        );

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        #[unsafe(method_family = none)]
        unsafe fn contentSharingPickerStartDidFailWithError(&self, error: &NSError);
    }
);

//! What the text menu offers beyond editing: look up, search and share.

use super::{controller, text_input};
use incular_platform::{TextSelectionAction, TextSelectionActionRequest};
use objc2::MainThreadOnly;
use objc2_foundation::{NSArray, NSCharacterSet, NSDictionary, NSString, NSURL};
use objc2_ui_kit::{
    UIActivityViewController, UIApplication, UIReferenceLibraryViewController, UITraitEnvironment,
    UIUserInterfaceIdiom,
};

pub(super) fn perform(request: &TextSelectionActionRequest) {
    let Some(controller) = controller() else {
        return;
    };
    let mtm = controller.mtm();
    let text = NSString::from_str(&request.text);
    match request.action {
        TextSelectionAction::LookUp => {
            let dictionary = UIReferenceLibraryViewController::initWithTerm(mtm.alloc(), &text);
            controller.presentViewController_animated_completion(&dictionary, true, None);
        }
        TextSelectionAction::SearchWeb => {
            let term = text.stringByAddingPercentEncodingWithAllowedCharacters(
                &NSCharacterSet::URLHostAllowedCharacterSet(),
            );
            let url = term.and_then(|term| {
                NSURL::URLWithString(&NSString::from_str(&format!("x-web-search://?{term}")))
            });
            if let Some(url) = url {
                // SAFETY: there are no options, so none of a wrong type.
                unsafe {
                    UIApplication::sharedApplication(mtm).openURL_options_completionHandler(
                        &url,
                        &NSDictionary::new(),
                        None,
                    );
                }
            }
        }
        TextSelectionAction::Share => {
            // SAFETY: a string is an item every activity knows.
            let sheet = unsafe {
                UIActivityViewController::initWithActivityItems_applicationActivities(
                    mtm.alloc(),
                    &NSArray::from_slice(&[text.as_ref()]),
                    None,
                )
            };
            // An iPad shows the sheet beside the text.
            // SAFETY: a plain property read.
            let pad = unsafe { controller.traitCollection().userInterfaceIdiom() }
                == UIUserInterfaceIdiom::Pad;
            if pad
                && let Some(popover) = sheet.popoverPresentationController()
                && let Some(view) = controller.incular_view()
            {
                popover.setSourceView(Some(&view));
                popover.setSourceRect(text_input::caret().unwrap_or_else(|| view.bounds()));
            }
            controller.presentViewController_animated_completion(&sheet, true, None);
        }
    }
}

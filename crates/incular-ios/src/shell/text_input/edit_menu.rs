//! The system's text menu (iOS 16), after Flutter's `UIEditMenuInteraction`
//! code in `FlutterTextInputView`.

use super::{super::selection, InputView};
use block2::RcBlock;
use incular_platform::{SystemContextMenuEntry, TextSelectionAction, TextSelectionActionRequest};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObject, ProtocolObject, Sel},
    sel,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSObjectProtocol, NSPoint, NSRect, NSString};
use objc2_ui_kit::{
    UIAction, UICommand, UIEditMenuConfiguration, UIEditMenuInteraction,
    UIEditMenuInteractionAnimating, UIEditMenuInteractionDelegate, UIMenu, UIMenuElement, UIView,
};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
};

pub(crate) struct DelegateIvars {
    view: Weak<InputView>,
    /// In the input view's coordinates.
    target: Cell<NSRect>,
    items: RefCell<Vec<SystemContextMenuEntry>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularEditMenuDelegate"]
    #[ivars = DelegateIvars]
    pub(crate) struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UIEditMenuInteractionDelegate for Delegate {
        #[unsafe(method_id(editMenuInteraction:menuForConfiguration:suggestedActions:))]
        fn menu(
            &self,
            _interaction: &UIEditMenuInteraction,
            _configuration: &UIEditMenuConfiguration,
            suggested: &NSArray<UIMenuElement>,
        ) -> Option<Retained<UIMenu>> {
            let elements: Vec<_> = self
                .ivars()
                .items
                .borrow()
                .iter()
                .filter_map(|item| self.element(item, suggested))
                .collect();
            Some(UIMenu::menuWithChildren(
                &NSArray::from_retained_slice(&elements),
                self.mtm(),
            ))
        }

        #[unsafe(method(editMenuInteraction:targetRectForConfiguration:))]
        fn target(
            &self,
            _interaction: &UIEditMenuInteraction,
            _configuration: &UIEditMenuConfiguration,
        ) -> NSRect {
            self.ivars().target.get()
        }

        #[unsafe(method(editMenuInteraction:willDismissMenuForConfiguration:animator:))]
        fn will_dismiss(
            &self,
            _interaction: &UIEditMenuInteraction,
            _configuration: &UIEditMenuConfiguration,
            _animator: &ProtocolObject<dyn UIEditMenuInteractionAnimating>,
        ) {
            super::super::defer(|shell| shell.engine.system_context_menu_dismissed());
        }
    }
);

impl Delegate {
    fn new(view: &InputView) -> Retained<Self> {
        let this = view.mtm().alloc::<Self>().set_ivars(DelegateIvars {
            view: Weak::new(view),
            target: Cell::new(NSRect::ZERO),
            items: RefCell::default(),
        });
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn element(
        &self,
        item: &SystemContextMenuEntry,
        suggested: &NSArray<UIMenuElement>,
    ) -> Option<Retained<UIMenuElement>> {
        let system = |action| {
            let command = command_in(suggested, action);
            if command.is_none() {
                // UIKit offers a command only while the field can perform it.
                tracing::warn!(?item, "the system menu has no such item now");
            }
            command.map(Retained::into_super)
        };
        match item {
            SystemContextMenuEntry::Copy => system(sel!(copy:)),
            SystemContextMenuEntry::Cut => system(sel!(cut:)),
            SystemContextMenuEntry::Paste => system(sel!(paste:)),
            SystemContextMenuEntry::SelectAll => system(sel!(selectAll:)),
            SystemContextMenuEntry::LiveText => system(sel!(captureTextFromCamera:)),
            SystemContextMenuEntry::LookUp(title) => {
                Some(self.selection_action(title, TextSelectionAction::LookUp))
            }
            SystemContextMenuEntry::SearchWeb(title) => {
                Some(self.selection_action(title, TextSelectionAction::SearchWeb))
            }
            SystemContextMenuEntry::Share(title) => {
                Some(self.selection_action(title, TextSelectionAction::Share))
            }
            SystemContextMenuEntry::Custom { id, title } => {
                let id = id.clone();
                Some(action(self.mtm(), title, move || {
                    super::super::with_shell(|shell| {
                        shell.engine.perform_system_context_menu_action(&id)
                    });
                }))
            }
        }
    }

    fn selection_action(&self, title: &str, kind: TextSelectionAction) -> Retained<UIMenuElement> {
        let view = self.ivars().view.clone();
        action(self.mtm(), title, move || {
            if let Some(view) = view.load() {
                selection::perform(&TextSelectionActionRequest {
                    action: kind,
                    text: view.selected_text(),
                });
            }
        })
    }
}

fn action(
    mtm: MainThreadMarker,
    title: &str,
    chosen: impl Fn() + 'static,
) -> Retained<UIMenuElement> {
    let handler = RcBlock::new(move |_action: NonNull<UIAction>| chosen());
    // SAFETY: UIKit copies the block, which is valid for the call.
    let action = unsafe {
        UIAction::actionWithTitle_image_identifier_handler(
            &NSString::from_str(title),
            None,
            None,
            RcBlock::as_ptr(&handler),
            mtm,
        )
    };
    Retained::into_super(action)
}

/// The command with this action anywhere in a menu.
fn command_in(elements: &NSArray<UIMenuElement>, action: Sel) -> Option<Retained<UICommand>> {
    elements.iter().find_map(|element| {
        match element.downcast::<UICommand>() {
            // SAFETY: a plain property read.
            Ok(command) => (unsafe { command.action() } == action).then_some(command),
            Err(element) => {
                let menu = element.downcast::<UIMenu>().ok()?;
                command_in(&menu.children(), action)
            }
        }
    })
}

/// The menu of one input view.
pub(crate) struct EditMenu {
    interaction: Retained<UIEditMenuInteraction>,
    /// The interaction holds it weakly.
    delegate: Retained<Delegate>,
}

impl EditMenu {
    pub(super) fn new(view: &InputView) -> Self {
        let delegate = Delegate::new(view);
        let interaction = UIEditMenuInteraction::initWithDelegate(
            view.mtm().alloc(),
            Some(ProtocolObject::from_ref(&*delegate)),
        );
        let host: &UIView = view;
        host.addInteraction(ProtocolObject::from_ref(&*interaction));
        Self {
            interaction,
            delegate,
        }
    }

    pub(super) fn show(&self, target: NSRect, items: Vec<SystemContextMenuEntry>) {
        self.delegate.ivars().target.set(target);
        self.delegate.ivars().items.replace(items);
        // SAFETY: there is no identifier, so none of a wrong type.
        let configuration = unsafe {
            UIEditMenuConfiguration::configurationWithIdentifier_sourcePoint(
                None,
                NSPoint::ZERO,
                self.delegate.mtm(),
            )
        };
        self.interaction
            .presentEditMenuWithConfiguration(&configuration);
    }

    pub(super) fn hide(&self) {
        self.interaction.dismissMenu();
    }
}

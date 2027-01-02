//! What a phone offers fields and pages: spell checking, other apps' text
//! actions, keyboard pictures, protected content and mouse cursors.
//!
//! A shell may supply these before the application opened its window, so the
//! engine keeps them and hands them over when it does.

use crate::MobileEngine;
use incular_config::ContentSensitivity;
use incular_platform::{
    CapabilitySupport, DefaultSpellCheckService, KeyboardInsertedContent, ProcessTextAction,
    SpellCheckService, TextInputClientId, WindowId,
};
use incular_runtime::MouseCursor;
use std::rc::Rc;

/// The system's spell checker, shared by the fields.
#[derive(Clone)]
struct SharedChecker(Rc<dyn SpellCheckService>);

impl SpellCheckService for SharedChecker {
    fn fetch_spell_check_suggestions(
        &self,
        locale: &incular_config::Locale,
        text: &str,
        done: incular_platform::SpellCheckCallback,
    ) {
        self.0.fetch_spell_check_suggestions(locale, text, done);
    }
}

#[derive(Default)]
pub(crate) struct HostServices {
    spell_checker: Option<SharedChecker>,
    process_text: Vec<ProcessTextAction>,
    /// The view's own setting, where the system has one.
    content_sensitivity: Option<ContentSensitivity>,
    cursor: MouseCursor,
}

impl MobileEngine {
    /// Offers the system's spell checker to fields that bring none, or takes
    /// it back when the user turned it off.
    pub fn set_spell_checker(&mut self, checker: Option<Rc<dyn SpellCheckService>>) {
        self.services.spell_checker = checker.map(SharedChecker);
        if let Some(id) = self.window_id() {
            self.bind_spell_checker(id);
        }
    }

    fn bind_spell_checker(&mut self, id: WindowId) {
        // Each field remembers its own last results.
        let provider = self.services.spell_checker.clone().map(|checker| {
            Rc::new(move || {
                Rc::new(DefaultSpellCheckService::with_native(checker.clone()))
                    as Rc<dyn SpellCheckService>
            }) as Rc<dyn Fn() -> Rc<dyn SpellCheckService>>
        });
        self.application
            .set_window_default_spell_check_provider(id, provider);
    }

    /// Supplies the text actions other apps offer for a selection.
    pub fn set_process_text_actions(&mut self, actions: Vec<ProcessTextAction>) {
        if let Some(id) = self.window_id() {
            self.application
                .set_window_process_text_actions(id, actions.clone());
        }
        self.services.process_text = actions;
    }

    /// Tells that the system or the shell can keep the view out of captures, and
    /// the view's setting now.
    pub fn set_content_sensitivity(&mut self, native: ContentSensitivity) {
        self.services.content_sensitivity = Some(native);
        if let Some(id) = self.window_id() {
            self.bind_content_sensitivity(id);
        }
    }

    fn bind_content_sensitivity(&mut self, id: WindowId) {
        let mut capabilities = crate::mobile_platform_capabilities();
        capabilities.window.exact_frame_rate =
            CapabilitySupport::from_supported(self.exact_frame_rate_supported);
        if let Some(native) = self.services.content_sensitivity {
            capabilities.window.content_sensitivity = CapabilitySupport::Supported;
            self.application
                .record_native_content_sensitivity(id, native);
        }
        let _ = self.application.set_window_capabilities(id, capabilities);
    }

    /// Hands a picture from the keyboard to the field of `client`. Returns
    /// whether the field took it.
    pub fn insert_keyboard_content(
        &mut self,
        client: TextInputClientId,
        content: KeyboardInsertedContent,
    ) -> bool {
        self.window_id().is_some_and(|id| {
            self.application
                .insert_window_keyboard_content(id, client, content)
        })
    }

    /// The cursor under the mouse, when it changed since the last call.
    pub fn take_mouse_cursor(&mut self) -> Option<MouseCursor> {
        // Where no region asks for a cursor, the system shows its arrow.
        let shown = |cursor| match cursor {
            MouseCursor::Defer => MouseCursor::Basic,
            cursor => cursor,
        };
        let cursor = shown(self.application.window_mouse_cursor(self.window_id()?)?);
        (shown(std::mem::replace(&mut self.services.cursor, cursor)) != cursor).then_some(cursor)
    }

    pub(crate) fn bind_services(&mut self, id: WindowId) {
        self.bind_spell_checker(id);
        self.application
            .set_window_process_text_actions(id, self.services.process_text.clone());
        self.bind_content_sensitivity(id);
    }
}

//! What Android offers for text: its spell checker, other apps' text actions
//! and the share sheet, following Flutter's `SpellCheckPlugin`,
//! `ProcessTextPlugin` and `PlatformPlugin.share`.

use super::{
    java::{self, Arg},
    with_shell,
};
use crate::activity_reports::{misspellings, process_text_actions};
use incular_platform::{
    ProcessTextRequest, SpellCheckCallback, SpellCheckService, TextSelectionAction,
    TextSelectionActionRequest,
};
use jni_sys::{JNIEnv, jboolean, jclass, jlong, jstring};
use std::{cell::RefCell, rc::Rc};

/// A text the spell checker works on, and who waits for the answer.
struct Check {
    text: String,
    done: SpellCheckCallback,
}

thread_local! {
    static CHECK: RefCell<Option<Check>> = const { RefCell::new(None) };
}

struct AndroidSpellChecker;

impl SpellCheckService for AndroidSpellChecker {
    fn fetch_spell_check_suggestions(
        &self,
        locale: &incular_config::Locale,
        text: &str,
        done: SpellCheckCallback,
    ) {
        // The checker answers one text at a time.
        let refused = CHECK.with_borrow_mut(|check| {
            if check.is_some() {
                return Some(done);
            }
            *check = Some(Check {
                text: text.to_owned(),
                done,
            });
            None
        });
        if let Some(done) = refused {
            done(None);
            return;
        }
        // The answer always comes later, so the engine may be running now.
        let asked = java::call_bool(
            c"checkSpelling",
            c"(Ljava/lang/String;Ljava/lang/String;)Z",
            &[Arg::Str(&locale.to_string()), Arg::Str(text)],
        );
        if !asked && let Some(check) = CHECK.take() {
            (check.done)(None);
        }
    }
}

/// The user turned the system's spell checker on or off.
pub(super) extern "system" fn native_spell_checker_available(
    _env: *mut JNIEnv,
    _class: jclass,
    available: jboolean,
) {
    with_shell(|shell| {
        let checker =
            (available != 0).then(|| Rc::new(AndroidSpellChecker) as Rc<dyn SpellCheckService>);
        shell.engine.set_spell_checker(checker);
    });
}

/// The checker's answer, as [`misspellings`] reads it; null when it failed.
pub(super) extern "system" fn native_spelling_results(
    env: *mut JNIEnv,
    _class: jclass,
    results: jstring,
) {
    // SAFETY: JNI passes this thread's environment and null or a `String`.
    let results = unsafe { java::string_from_java(env, results) };
    if let Some(check) = CHECK.take() {
        with_shell(|_| {
            (check.done)(results.map(|results| misspellings(&check.text, &results)));
        });
    }
}

/// Opens Android's share sheet. It has no dictionary and leaves the web
/// search to other apps' text actions.
pub(super) fn perform(request: &TextSelectionActionRequest) {
    if request.action == TextSelectionAction::Share {
        java::call_void(
            c"shareText",
            c"(Ljava/lang/String;)V",
            &[Arg::Str(&request.text)],
        );
    }
}

/// Opens the app whose text action the user chose.
pub(super) fn process(request: &ProcessTextRequest) {
    java::call_void(
        c"processText",
        c"(JLjava/lang/String;Ljava/lang/String;Z)V",
        &[
            Arg::Long(request.token.cast_signed()),
            Arg::Str(&request.action_id),
            Arg::Str(&request.text),
            Arg::Bool(request.read_only),
        ],
    );
}

/// The text actions other apps offer.
pub(super) extern "system" fn native_process_text_actions(
    env: *mut JNIEnv,
    _class: jclass,
    actions: jstring,
) {
    // SAFETY: JNI passes this thread's environment and a valid `String`.
    let actions = unsafe { java::string_from_java(env, actions) }.unwrap_or_default();
    with_shell(|shell| {
        shell
            .engine
            .set_process_text_actions(process_text_actions(&actions));
    });
}

/// The other app finished with the text, or could not be opened.
pub(super) extern "system" fn native_process_text_result(
    env: *mut JNIEnv,
    _class: jclass,
    token: jlong,
    succeeded: jboolean,
    text: jstring,
) {
    // SAFETY: JNI passes this thread's environment and null or a `String`.
    let text = unsafe { java::string_from_java(env, text) };
    with_shell(|shell| {
        let token = token.cast_unsigned();
        if succeeded != 0 {
            shell.engine.complete_process_text_result(token, text);
        } else {
            shell.engine.complete_process_text_request(token, false);
        }
    });
}

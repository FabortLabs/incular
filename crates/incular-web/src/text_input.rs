//! Text input through a hidden page element.
//!
//! Winit's browser backend has no IME: composition never starts on a canvas,
//! and touch devices only show an on-screen keyboard for an editable element.
//! While a text field is focused, a transparent `<textarea>` therefore sits
//! at its caret and holds the page focus:
//!
//! - Ordinary key presses are forwarded to the window's canvas unchanged, so
//!   Winit and the application handle them exactly as without the element.
//! - Composition (`compositionupdate`, `compositionend`) becomes IME preedit
//!   and commit events.
//! - On-screen keyboards, which often report every key as "Unidentified"
//!   (key code 229), deliver text through `input` events, which become
//!   commits; deletions and line breaks become Backspace, Delete and Enter,
//!   with the modifiers that delete a word or a line where the edit does.
//!
//! The element keeps one placeholder character so a Backspace on an
//! otherwise empty field still produces an `input` event to translate.
//!
//! A screen reader follows the page focus, so for one the element goes by the
//! name of the field. It also has the field's text and selection then, which
//! the reader reads from: in read-only fields always, and in the others
//! unless the device is made for touch. An on-screen keyboard would compose
//! again what the element has, and the word would come twice.

use std::{cell::RefCell, ops::Range, sync::Arc};

use incular_core::{
    Code, ImeEvent, InputEvent, KeyState, KeyboardEvent, KeyboardKey, Location, Modifiers, NamedKey,
};
use incular_platform::{
    PlatformEvent, TextCapitalization, TextInputClientId, TextInputCommand, TextInputState,
    TextInputType,
};
use incular_runtime::TextShortcutPlatform;
use wasm_bindgen::{JsCast, closure::Closure};
use winit::{platform::web::WindowExtWebSys as _, window::WindowId};

const PLACEHOLDER: &str = " ";

const ELEMENT_STYLE: &str = "position:fixed;margin:0;padding:0;border:0;outline:none;\
     opacity:0;color:transparent;caret-color:transparent;background:transparent;\
     resize:none;overflow:hidden;white-space:pre;pointer-events:none;z-index:-1;\
     font-size:16px;line-height:1;";

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static FIELD: RefCell<Option<(WindowId, EditedField)>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Vec<(WindowId, PlatformEvent)>> = const { RefCell::new(Vec::new()) };
}

struct Editor {
    element: web_sys::HtmlTextAreaElement,
    client: Option<Client>,
    composing: bool,
    read_only: bool,
    /// Never place an obscured value in a plain DOM textarea.
    is_password: bool,
    mirror: Option<Mirror>,
    listeners: Vec<EditorListener>,
}

/// What a screen reader says about the field that is being edited.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditedField {
    pub(crate) label: Option<String>,
    pub(crate) attributes: [(&'static str, Option<String>); 5],
}

#[derive(Clone)]
struct Client {
    canvas: web_sys::HtmlCanvasElement,
    window: WindowId,
    id: TextInputClientId,
}

struct EditorListener {
    element: web_sys::HtmlTextAreaElement,
    name: &'static str,
    callback: Closure<dyn FnMut(web_sys::Event)>,
}

impl Drop for EditorListener {
    fn drop(&mut self) {
        let _ = self
            .element
            .remove_event_listener_with_callback(self.name, self.callback.as_ref().unchecked_ref());
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.listeners.clear();
        self.element.remove();
    }
}

/// The text of a field as the element shows it.
#[derive(Default)]
struct Mirror {
    selection: Option<(u32, u32)>,
    /// The text that the element holds.
    text: Option<Arc<str>>,
    /// The last end of a selection in `text`, in bytes and in UTF-16.
    position: (usize, u32),
}

impl Mirror {
    /// The UTF-16 offset of a byte of `text`, counted from the last one.
    fn utf16_offset(&mut self, text: &str, byte: usize) -> Option<u32> {
        if !text.is_char_boundary(byte) {
            return None;
        }
        let (from, units) = self.position;
        let count = |range: Range<usize>| u32::try_from(text[range].encode_utf16().count()).ok();
        let units = if byte < from {
            units - count(byte..from)?
        } else {
            units.checked_add(count(from..byte)?)?
        };
        self.position = (byte, units);
        Some(units)
    }
}

pub(crate) fn take_events() -> Vec<(WindowId, PlatformEvent)> {
    EVENTS.take()
}

/// Whether `target` is the editing element, which stands in for a canvas.
pub(crate) fn is_editor(target: &web_sys::EventTarget) -> bool {
    EDITOR.with_borrow(|editor| {
        editor
            .as_ref()
            .is_some_and(|editor| editor.owns_target(target))
    })
}

fn is_attached_editor(target: &web_sys::EventTarget) -> bool {
    EDITOR.with_borrow(|editor| {
        editor
            .as_ref()
            .is_some_and(|editor| editor.client.is_some() && editor.owns_target(target))
    })
}

impl Editor {
    /// Whether the element has the text of the field.
    fn mirrors(&self) -> bool {
        !self.is_password && (self.read_only || reads_from_element())
    }

    fn owns_target(&self, target: &web_sys::EventTarget) -> bool {
        self.element.unchecked_ref::<web_sys::EventTarget>() == target
    }
}

pub(crate) fn apply(window: &winit::window::Window, command: &TextInputCommand) {
    let Some(canvas) = window.canvas() else {
        return;
    };
    apply_to_canvas(window.id(), canvas, command);
}

pub(crate) fn apply_to_canvas(
    window: WindowId,
    canvas: web_sys::HtmlCanvasElement,
    command: &TextInputCommand,
) {
    match command {
        TextInputCommand::SetClient {
            configuration,
            state,
            caret_rect,
        } => {
            if !configuration.enabled {
                if client().is_some_and(|(client, _)| client.window == window) {
                    deactivate();
                }
                return;
            }
            let Some(element) = editor_element(Client {
                canvas: canvas.clone(),
                window,
                id: configuration.client,
            }) else {
                return;
            };
            configure(&element, configuration);
            element.set_read_only(configuration.read_only);
            EDITOR.with_borrow_mut(|editor| {
                let Some(editor) = editor else {
                    return;
                };
                if let Some(client) = &mut editor.client {
                    client.canvas = canvas.clone();
                }
                editor.read_only = configuration.read_only;
                editor.is_password = incular_platform::autofill::is_password_input(
                    configuration.obscure_text,
                    configuration.input_type,
                    configuration.traits.autofill_hints.as_deref(),
                );
                if configuration.read_only {
                    editor.composing = false;
                }
                if editor.mirror.take().is_some() && !editor.mirrors() {
                    reset_value(&element);
                }
            });
            sync_mirror(&element, configuration.client, state);
            place(&element, &canvas, caret_rect);
            focus(&element);
        }
        TextInputCommand::SetCaretRect { client, rect } => {
            if let Some(element) = active_element(window, *client) {
                place(&element, &canvas, rect);
                focus(&element);
            }
        }
        TextInputCommand::Update { client, state } => {
            if let Some(element) = active_element(window, *client) {
                sync_mirror(&element, *client, state);
                focus(&element);
            }
        }
        TextInputCommand::Show { client } => {
            // A click on the canvas moves the page focus there while the
            // field stays focused in the application.
            if let Some(element) = active_element(window, *client) {
                focus(&element);
            }
        }
        // The browser controls when to save a form; there is no explicit
        // native autofill commit/cancel for the hidden IME input.
        TextInputCommand::FinishAutofillContext { .. } => {}
        TextInputCommand::Hide { client } | TextInputCommand::Clear { client } => {
            if active_element(window, *client).is_some() {
                deactivate();
            }
        }
    }
}

fn active_element(window: WindowId, id: TextInputClientId) -> Option<web_sys::HtmlTextAreaElement> {
    EDITOR.with_borrow(|editor| {
        let editor = editor.as_ref()?;
        let active = editor.client.as_ref()?;
        (active.window == window && active.id == id).then(|| editor.element.clone())
    })
}

/// Ends editing and returns page focus to the canvas. Keep the retiring
/// element identifiable just through that handoff so Winit does not
/// interpret it as gaining a new window focus.
fn deactivate() {
    let finished = EDITOR.with_borrow_mut(|editor| {
        let editor = editor.as_mut()?;
        let client = editor.client.take()?;
        Some((editor.element.clone(), client, editor.composing))
    });
    let Some((element, client, composing)) = finished else {
        return;
    };
    if composing {
        push(&client, InputEvent::Ime(ImeEvent::End));
    }
    if is_focused(&element) {
        let _ = client.canvas.focus();
    }
    // Callbacks on the old element cannot address the next editor; not
    // even a delayed compositionend has a listener on that retired node.
    drop(EDITOR.take());
}

fn editor_element(client: Client) -> Option<web_sys::HtmlTextAreaElement> {
    if let Some(element) = active_element(client.window, client.id) {
        return Some(element);
    }
    deactivate();
    let document = web_sys::window()?.document()?;
    let element = document
        .create_element("textarea")
        .ok()?
        .dyn_into::<web_sys::HtmlTextAreaElement>()
        .ok()?;
    element.set_attribute("style", ELEMENT_STYLE).ok()?;
    element.set_attribute("tabindex", "-1").ok()?;
    reset_value(&element);
    document.body()?.append_child(&element).ok()?;
    let listeners = listen(&element);
    FIELD.with_borrow(|field| {
        let field = field
            .as_ref()
            .filter(|(window, _)| *window == client.window);
        describe(&element, field.map(|(_, field)| field));
    });
    EDITOR.set(Some(Editor {
        element: element.clone(),
        client: Some(client),
        composing: false,
        read_only: false,
        is_password: false,
        mirror: None,
        listeners,
    }));
    Some(element)
}

/// Picks the on-screen keyboard and its action key, and keeps browser text
/// assistance out of fields that must not have it.
fn configure(
    element: &web_sys::HtmlTextAreaElement,
    configuration: &incular_platform::TextInputConfiguration,
) {
    let mode = configuration.input_type.flutter_html_input_mode();
    incular_platform::update_dom_enter_key_hint(element, configuration.action);
    let assisted = !incular_platform::autofill::is_password_input(
        configuration.obscure_text,
        configuration.input_type,
        configuration.traits.autofill_hints.as_deref(),
    ) && !matches!(
        configuration.input_type,
        TextInputType::Email | TextInputType::Url
    );
    let traits = &configuration.traits;
    // Flutter web: the first autofill hint, `on` for an autofill client
    // without hints, and `off` when autofill is disabled.
    let autocomplete = traits.autofill_hints.as_ref().map_or("off", |hints| {
        hints
            .first()
            .map_or("on", |hint| browser_autofill_hint(hint))
    });
    let autocapitalize = match traits.text_capitalization {
        TextCapitalization::Words => "words",
        TextCapitalization::Characters => "characters",
        TextCapitalization::Sentences => "sentences",
        TextCapitalization::None => "off",
    };
    for (name, value) in [
        ("inputmode", mode),
        ("autocomplete", autocomplete),
        ("autocorrect", if traits.autocorrect { "on" } else { "off" }),
        ("autocapitalize", autocapitalize),
        ("spellcheck", if assisted { "true" } else { "false" }),
    ] {
        let _ = element.set_attribute(name, value);
    }
}

/// Flutter web's `BrowserAutofillHints`: Flutter `AutofillHints` names to
/// HTML `autocomplete` tokens; unknown names pass through unchanged.
fn browser_autofill_hint(hint: &str) -> &str {
    match hint {
        "birthday" => "bday",
        "birthdayDay" => "bday-day",
        "birthdayMonth" => "bday-month",
        "birthdayYear" => "bday-year",
        "countryCode" => "country",
        "countryName" => "country-name",
        "creditCardExpirationDate" => "cc-exp",
        "creditCardExpirationMonth" => "cc-exp-month",
        "creditCardExpirationYear" => "cc-exp-year",
        "creditCardFamilyName" => "cc-family-name",
        "creditCardGivenName" => "cc-given-name",
        "creditCardMiddleName" => "cc-additional-name",
        "creditCardName" => "cc-name",
        "creditCardNumber" => "cc-number",
        "creditCardSecurityCode" => "cc-csc",
        "creditCardType" => "cc-type",
        "email" => "email",
        "familyName" => "family-name",
        "fullStreetAddress" => "street-address",
        "gender" => "sex",
        "givenName" => "given-name",
        "impp" => "impp",
        "jobTitle" => "organization-title",
        "language" => "language",
        "middleName" => "additional-name",
        "name" => "name",
        "namePrefix" => "honorific-prefix",
        "nameSuffix" => "honorific-suffix",
        "newPassword" => "new-password",
        "nickname" => "nickname",
        "oneTimeCode" => "one-time-code",
        "organizationName" => "organization",
        "password" => "current-password",
        "photo" => "photo",
        "postalCode" => "postal-code",
        "streetAddressLevel1" => "address-level1",
        "streetAddressLevel2" => "address-level2",
        "streetAddressLevel3" => "address-level3",
        "streetAddressLevel4" => "address-level4",
        "streetAddressLine1" => "address-line1",
        "streetAddressLine2" => "address-line2",
        "streetAddressLine3" => "address-line3",
        "telephoneNumber" => "tel",
        "telephoneNumberAreaCode" => "tel-area-code",
        "telephoneNumberCountryCode" => "tel-country-code",
        "telephoneNumberExtension" => "tel-extension",
        "telephoneNumberLocal" => "tel-local",
        "telephoneNumberLocalPrefix" => "tel-local-prefix",
        "telephoneNumberLocalSuffix" => "tel-local-suffix",
        "telephoneNumberNational" => "tel-national",
        "transactionAmount" => "transaction-amount",
        "transactionCurrency" => "transaction-currency",
        "url" => "url",
        "username" => "username",
        other => other,
    }
}

/// Moves the element over the caret so candidate windows open beside it.
/// Caret rectangles are logical pixels in the canvas, which are CSS pixels.
fn place(
    element: &web_sys::HtmlTextAreaElement,
    canvas: &web_sys::HtmlCanvasElement,
    caret: &incular_core::Rect,
) {
    let bounds = canvas.get_bounding_client_rect();
    let style = element.style();
    let left = bounds.left() + f64::from(caret.origin.x);
    let top = bounds.top() + f64::from(caret.origin.y);
    let _ = style.set_property("left", &format!("{left}px"));
    let _ = style.set_property("top", &format!("{top}px"));
    let _ = style.set_property("width", &format!("{}px", caret.size.width.max(1.0)));
    let _ = style.set_property("height", &format!("{}px", caret.size.height.max(1.0)));
}

fn focus(element: &web_sys::HtmlTextAreaElement) {
    if !is_focused(element) {
        let options = web_sys::FocusOptions::new();
        options.set_prevent_scroll(true);
        let _ = element.focus_with_options(&options);
    }
}

fn is_focused(element: &web_sys::HtmlTextAreaElement) -> bool {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.active_element())
        .is_some_and(|active| active == *element.unchecked_ref::<web_sys::Element>())
}

fn reset_value(element: &web_sys::HtmlTextAreaElement) {
    element.set_value(PLACEHOLDER);
    let end = PLACEHOLDER.len() as u32;
    let _ = element.set_selection_range(end, end);
}

fn sync_mirror(
    element: &web_sys::HtmlTextAreaElement,
    id: TextInputClientId,
    state: &TextInputState,
) {
    // Most fields are editable, and without a reader the element never has
    // their text.
    let Some((set_text, selection)) = EDITOR.with_borrow_mut(|editor| {
        let editor = editor.as_mut()?;
        if editor.client.as_ref()?.id != id || !editor.mirrors() {
            return None;
        }
        let client = editor.mirror.get_or_insert_default();
        let set_text = client.text.as_ref() != Some(&state.text);
        if set_text {
            client.position = (0, 0);
        }
        let base = client.utf16_offset(&state.text, state.selection_start);
        let extent = base.and_then(|_| client.utf16_offset(&state.text, state.selection_end));
        client.selection = base.zip(extent);
        client.text = client.selection.map(|_| state.text.clone());
        // The input method owns the element until the composition ends.
        (!editor.composing).then_some((set_text, client.selection))
    }) else {
        return;
    };
    let Some((base, extent)) = selection else {
        reset_value(element);
        return;
    };
    if set_text {
        element.set_value(&state.text);
    }
    select(element, base, extent);
}

fn select(element: &web_sys::HtmlTextAreaElement, base: u32, extent: u32) {
    let direction = if base > extent { "backward" } else { "forward" };
    let _ =
        element.set_selection_range_with_direction(base.min(extent), base.max(extent), direction);
}

fn report_read_only_selection(element: &web_sys::HtmlTextAreaElement) {
    if !is_focused(element) {
        return;
    }
    let (Some(start), Some(end)) = (
        element.selection_start().ok().flatten(),
        element.selection_end().ok().flatten(),
    ) else {
        return;
    };
    let backward = element.selection_direction().ok().flatten().as_deref() == Some("backward");
    let (base, extent) = if backward { (end, start) } else { (start, end) };
    let active = EDITOR.with_borrow_mut(|editor| {
        let editor = editor.as_mut()?;
        let window = editor.client.as_ref()?.window;
        let id = editor.client.as_ref()?.id;
        if !editor.read_only {
            return None;
        }
        let mirror = editor.mirror.as_mut()?;
        if mirror.selection == Some((base, extent)) {
            return None;
        }
        mirror.selection = Some((base, extent));
        Some((window, id))
    });
    if let Some((window, client)) = active {
        push_platform(
            window,
            PlatformEvent::Input(InputEvent::Ime(ImeEvent::ReadOnlySelection {
                client: client.get(),
                base: base as usize,
                extent: extent as usize,
            })),
        );
    }
}

fn read_only_active() -> bool {
    EDITOR.with_borrow(|editor| editor.as_ref().is_some_and(|editor| editor.read_only))
}

/// Whether a reader is there that reads an editable field from the element.
fn reads_from_element() -> bool {
    crate::semantics::is_enabled()
        && !web_sys::window()
            .and_then(|window| window.match_media("(pointer: coarse)").ok().flatten())
            .is_some_and(|touch| touch.matches())
}

/// Tells a reader which field is being edited in `window`, if any is.
pub(crate) fn name_editor(window: WindowId, field: Option<EditedField>) {
    let is_news = FIELD.with_borrow_mut(|known| {
        let old = known
            .as_ref()
            .filter(|(of, _)| *of == window)
            .map(|(_, field)| field);
        let is_news = old != field.as_ref();
        if is_news {
            *known = field.clone().map(|field| (window, field));
        }
        is_news
    });
    let element = EDITOR.with_borrow(|editor| {
        let editor = editor.as_ref()?;
        (editor.client.as_ref()?.window == window).then(|| editor.element.clone())
    });
    if is_news && let Some(element) = element {
        describe(&element, field.as_ref());
    }
}

fn describe(element: &web_sys::HtmlTextAreaElement, field: Option<&EditedField>) {
    let set = |name: &str, value: Option<&str>| {
        let _ = match value {
            Some(value) => element.set_attribute(name, value),
            None => element.remove_attribute(name),
        };
    };
    // Without a reader, the page should not seem to have a field of its own.
    set("aria-hidden", field.is_none().then_some("true"));
    set("aria-label", field.and_then(|field| field.label.as_deref()));
    for (name, value) in field.iter().flat_map(|field| &field.attributes) {
        set(name, value.as_deref());
    }
}

/// Undoes what the browser did to the element's text.
fn restore_value(element: &web_sys::HtmlTextAreaElement) {
    let shown = EDITOR.with_borrow(|editor| {
        let mirror = editor.as_ref()?.mirror.as_ref()?;
        Some((mirror.text.clone()?, mirror.selection?))
    });
    match shown {
        Some((text, (base, extent))) => {
            element.set_value(&text);
            select(element, base, extent);
        }
        None => reset_value(element),
    }
}

fn client() -> Option<(Client, bool)> {
    EDITOR.with_borrow(|editor| {
        let editor = editor.as_ref()?;
        Some((editor.client.clone()?, editor.composing))
    })
}

fn push(client: &Client, input: InputEvent) {
    push_platform(
        client.window,
        PlatformEvent::TextInputForClient {
            client: client.id,
            input,
        },
    );
}

fn push_platform(window: WindowId, event: PlatformEvent) {
    EVENTS.with_borrow_mut(|events| events.push((window, event)));
    crate::wake_host();
}

fn set_composing(composing: bool) {
    EDITOR.with_borrow_mut(|editor| {
        if let Some(editor) = editor {
            editor.composing = composing;
        }
    });
}

fn listen(element: &web_sys::HtmlTextAreaElement) -> Vec<EditorListener> {
    let mut listeners = Vec::with_capacity(8);
    let mut add = |element: &web_sys::HtmlTextAreaElement,
                   name: &'static str,
                   callback: Closure<dyn FnMut(web_sys::Event)>| {
        if element
            .add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())
            .is_ok()
        {
            listeners.push(EditorListener {
                element: element.clone(),
                name,
                callback,
            });
        }
    };

    fn typed<E: JsCast + 'static>(
        mut handler: impl FnMut(E) + 'static,
    ) -> Closure<dyn FnMut(web_sys::Event)> {
        Closure::new(move |event: web_sys::Event| {
            if event.target().as_ref().is_some_and(is_attached_editor)
                && let Ok(event) = event.dyn_into::<E>()
            {
                handler(event);
            }
        })
    }

    add(
        element,
        "keydown",
        typed(|event: web_sys::KeyboardEvent| forward_key(&event)),
    );
    add(
        element,
        "keyup",
        typed(|event: web_sys::KeyboardEvent| forward_key(&event)),
    );
    add(
        element,
        "select",
        typed(|event: web_sys::Event| {
            if let Some(element) = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::HtmlTextAreaElement>().ok())
            {
                report_read_only_selection(&element);
            }
        }),
    );
    add(
        element,
        "compositionstart",
        typed(|_: web_sys::CompositionEvent| {
            if !read_only_active() {
                set_composing(true);
            }
        }),
    );
    add(
        element,
        "compositionupdate",
        typed(|event: web_sys::CompositionEvent| {
            if read_only_active() {
                return;
            }
            if let Some((client, true)) = client() {
                let text = event.data().unwrap_or_default();
                let end = text.len();
                push(
                    &client,
                    InputEvent::Ime(ImeEvent::Preedit {
                        text,
                        selection: Some((end, end)),
                    }),
                );
            }
        }),
    );
    add(
        element,
        "compositionend",
        typed(|event: web_sys::CompositionEvent| {
            if read_only_active() {
                return;
            }
            if let Some((client, true)) = client() {
                set_composing(false);
                push(
                    &client,
                    InputEvent::Ime(ImeEvent::Commit(event.data().unwrap_or_default())),
                );
            }
            if let Some(element) = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::HtmlTextAreaElement>().ok())
            {
                restore_value(&element);
            }
        }),
    );
    add(
        element,
        "input",
        typed(|event: web_sys::InputEvent| {
            if read_only_active() {
                return;
            }
            let Some(element) = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::HtmlTextAreaElement>().ok())
            else {
                return;
            };
            let Some((client, composing)) = client() else {
                restore_value(&element);
                return;
            };
            if composing || event.is_composing() {
                return;
            }
            let platform = TextShortcutPlatform::current();
            let word = platform.delete_word_modifiers();
            let line = platform.delete_line_modifiers();
            let backspace =
                |modifiers| press(&client, NamedKey::Backspace, Code::Backspace, modifiers);
            let delete = |modifiers| press(&client, NamedKey::Delete, Code::Delete, modifiers);
            match event.input_type().as_str() {
                // The element never holds a word that the browser could correct,
                // so a replacement is new text like the others.
                "insertText" | "insertReplacementText" | "insertFromPaste" => {
                    if let Some(text) = event.data().filter(|text| !text.is_empty()) {
                        push(&client, InputEvent::Ime(ImeEvent::Commit(text)));
                    }
                }
                "deleteContentBackward" => backspace(Modifiers::empty()),
                "deleteWordBackward" => backspace(word),
                "deleteSoftLineBackward" | "deleteHardLineBackward" => backspace(line),
                "deleteContentForward" => delete(Modifiers::empty()),
                "deleteWordForward" => delete(word),
                "deleteSoftLineForward" | "deleteHardLineForward" => delete(line),
                "insertLineBreak" | "insertParagraph" => {
                    press(&client, NamedKey::Enter, Code::Enter, Modifiers::empty());
                }
                _ => {}
            }
            restore_value(&element);
        }),
    );
    add(
        element,
        "blur",
        typed(|event: web_sys::FocusEvent| {
            // Losing the page focus to anything but the field's canvas is the
            // window losing focus; Winit only listens on the canvas.
            let Some((client, composing)) = client() else {
                return;
            };
            let to_canvas = event.related_target().is_some_and(|target| {
                target == *client.canvas.unchecked_ref::<web_sys::EventTarget>()
            });
            if composing {
                set_composing(false);
                push(&client, InputEvent::Ime(ImeEvent::End));
            }
            if !to_canvas && let Ok(blur) = web_sys::FocusEvent::new("blur") {
                let _ = client.canvas.dispatch_event(&blur);
            }
        }),
    );
    listeners
}

/// Hands a key press to Winit on the canvas. Keys that belong to a
/// composition, or that an on-screen keyboard leaves unidentified (229),
/// stay with the element and arrive as composition or `input` events.
fn forward_key(event: &web_sys::KeyboardEvent) {
    if event.is_composing() || event.key_code() == 229 {
        return;
    }
    let Some((client, composing)) = client() else {
        return;
    };
    if composing {
        return;
    }
    if crate::page_events::forward_traversal_key(event, &client.canvas) {
        return;
    }
    // The element must not insert the text itself; Winit's key event does.
    event.prevent_default();
    dispatch_key_copy(event, &client.canvas);
}

/// Dispatches a copy of a key event to `canvas`, where Winit receives it.
pub(crate) fn dispatch_key_copy(
    event: &web_sys::KeyboardEvent,
    canvas: &web_sys::HtmlCanvasElement,
) {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(&event.key());
    init.set_code(&event.code());
    init.set_location(event.location());
    init.set_repeat(event.repeat());
    init.set_ctrl_key(event.ctrl_key());
    init.set_shift_key(event.shift_key());
    init.set_alt_key(event.alt_key());
    init.set_meta_key(event.meta_key());
    init.set_bubbles(true);
    init.set_cancelable(true);
    if let Ok(forwarded) =
        web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(&event.type_(), &init)
    {
        let _ = canvas.dispatch_event(&forwarded);
    }
}

/// A key press synthesized for an on-screen keyboard edit. It is queued
/// behind the commits before it rather than handed to Winit, which would
/// deliver it first.
fn press(client: &Client, key: NamedKey, code: Code, modifiers: Modifiers) {
    for state in [KeyState::Down, KeyState::Up] {
        push(
            client,
            InputEvent::Key(KeyboardEvent {
                state,
                key: KeyboardKey::Named(key),
                code,
                location: Location::Standard,
                modifiers,
                repeat: false,
                is_composing: false,
            }),
        );
    }
}

/// Keeps Winit from seeing the canvas lose focus to the editing element or a
/// semantic element (and regain it), which the application would treat as the
/// window losing focus.
pub(crate) fn install() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let hide_handoff =
        Closure::<dyn FnMut(web_sys::FocusEvent)>::new(|event: web_sys::FocusEvent| {
            let on_canvas = event
                .target()
                .is_some_and(|target| target.dyn_ref::<web_sys::HtmlCanvasElement>().is_some());
            if on_canvas
                && event.related_target().is_some_and(|other| {
                    is_editor(&other) || crate::semantics::is_semantics_element(&other)
                })
            {
                event.stop_immediate_propagation();
            }
        });
    for kind in ["blur", "focus"] {
        let _ = window.add_event_listener_with_callback_and_bool(
            kind,
            hide_handoff.as_ref().unchecked_ref(),
            true,
        );
    }
    hide_handoff.forget();
}

//! Flutter's `TextSelectionGestureDetectorBuilder` secondary-click handling
//! for text fields (`widgets/text_selection.dart`) and the editable context
//! menu it opens (`EditableTextState.showToolbar`,
//! `contextMenuButtonItems`).

use super::*;
use crate::text_shortcuts::{TextIntent, TextShortcutPlatform};
use incular_config::Axis;
use incular_core::{DragStartBehavior, SECONDARY_POINTER_BUTTON};
use incular_gestures::{VelocityTracker, VelocityTrackerKind};
use incular_platform::{
    CheckedSystemContextMenuError, SystemContextMenuCommand, SystemContextMenuController,
    SystemContextMenuError, SystemContextMenus, TextSelectionAction, TextSelectionActionRequest,
};
use incular_text::{
    FlutterTextSelection, SelectionChangedCause, TextAffinity, is_layout_whitespace,
    word_boundary_at,
};
use incular_widgets::internal::{
    PointerLocalTransform, TextSelectionHandleEndpoint,
    gesture_constants::{LONG_PRESS_TIMEOUT, PAN_SLOP, PRECISE_POINTER_HIT_SLOP, TOUCH_SLOP},
};
use incular_widgets::{ContextMenuButtonItem, ContextMenuButtonType, TextSelectionToolbarAnchors};

// A mobile host may replace its surface before an activity returns.
static NEXT_PROCESS_TEXT_TOKEN: incular_core::IdGenerator = incular_core::IdGenerator::new();

fn editor_tap_slop(kind: PointerDeviceKind) -> f32 {
    if kind == PointerDeviceKind::Mouse {
        PRECISE_POINTER_HIT_SLOP
    } else {
        TOUCH_SLOP
    }
}

/// A secondary press that went down on a text field
/// (`onSecondaryTapDown`), waiting for its release.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SecondaryTextPress {
    device: u64,
    pointer: u64,
    field: ElementId,
    position: Offset,
    /// `_lastSecondaryTapWasOnSelection`.
    on_selection: bool,
    /// Whether the field's menu was open before this press dismissed it,
    /// so `toggleToolbar` closes it instead of reopening it.
    menu_was_showing: bool,
}

#[derive(Default)]
pub(super) struct MountedSystemContextMenu {
    menus: SystemContextMenus,
    owner: Option<(MountedTextInputConnection, SystemContextMenuController)>,
    commands: Vec<SystemContextMenuCommand>,
    watch: Option<SystemContextMenuWatch>,
    /// The mounted `SystemContextMenu` widget driving this menu, if any.
    widget: Option<incular_widgets::SystemContextMenuRequest>,
}

struct SystemContextMenuWatch {
    controller: incular_text::TextEditingController,
    changed: Rc<Cell<bool>>,
    _subscription: incular_text::TextEditingSubscription,
}

impl MountedSystemContextMenu {
    pub(super) fn needs_frame(&self) -> bool {
        self.watch.as_ref().is_some_and(|watch| watch.changed.get())
    }

    fn watch(
        &mut self,
        controller: incular_text::TextEditingController,
        notify: impl Fn() + 'static,
    ) {
        if let Some(watch) = self.watch.as_ref()
            && watch.controller == controller
        {
            watch.changed.set(false);
            return;
        }
        let changed = Rc::new(Cell::new(false));
        let request = changed.clone();
        let subscription = controller.observe(move |_| {
            if !request.replace(true) {
                notify();
            }
        });
        self.watch = Some(SystemContextMenuWatch {
            controller,
            changed,
            _subscription: subscription,
        });
    }

    fn close(&mut self) {
        self.watch = None;
        if let Some((_, owner)) = self.owner.take() {
            self.commands.extend(self.menus.dispose_controller(&owner));
        }
    }
}

impl Runtime {
    /// Before transient dismissal runs for a press: whether the menu of the
    /// field under `position` is open.
    pub(super) fn text_menu_open_at(&self, position: Offset) -> bool {
        let menu = match self.tree.text_field_at(position) {
            Some(field) => self.tree.text_field_toolbar_state(field),
            None => self
                .tree
                .selectable_text_at(position)
                .and_then(|label| self.tree.selectable_text_context_menu(label)),
        };
        menu.is_some_and(|menu| menu.is_showing())
    }

    /// Feeds secondary-button transitions to text fields. Returns whether the
    /// event changed anything.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors the pointer event fields Flutter's gesture builder receives"
    )]
    pub(super) fn text_secondary_pointer(
        &mut self,
        phase: PointerPhase,
        button: Option<u32>,
        device: u64,
        pointer: u64,
        position: Offset,
        hit: &PointerHitTest,
        menu_was_showing: bool,
    ) -> bool {
        match phase {
            PointerPhase::Down if button == Some(SECONDARY_POINTER_BUTTON) => {
                let Some(field) = self.tree.text_field_for_hit(hit) else {
                    self.secondary_text_press = None;
                    return self.tree.selectable_text_for_hit(hit).is_some_and(|label| {
                        self.selectable_text_right_click(label, position, menu_was_showing)
                    });
                };
                if self.text_field_leaves_pointer_to_caller(field) {
                    self.secondary_text_press = None;
                    return false;
                }
                let selection = self
                    .tree
                    .text_controller(field)
                    .map(|controller| controller.selection());
                let on_selection = self
                    .tree
                    .text_field_position_at(field, position)
                    .zip(selection)
                    .is_some_and(|((offset, _), selection)| {
                        selection.start() <= offset && selection.end() >= offset
                    });
                self.secondary_text_press = Some(SecondaryTextPress {
                    device,
                    pointer,
                    field,
                    position,
                    on_selection,
                    menu_was_showing,
                });
                false
            }
            PointerPhase::Up if button == Some(SECONDARY_POINTER_BUTTON) => {
                let Some(press) = self.secondary_text_press.take() else {
                    return false;
                };
                if press.device != device
                    || press.pointer != pointer
                    || self.tree.text_field_for_hit(hit) != Some(press.field)
                {
                    return false;
                }
                self.text_field_secondary_tap(press)
            }
            PointerPhase::Cancel => {
                self.secondary_text_press = None;
                false
            }
            _ => false,
        }
    }

    /// `TextSelectionGestureDetectorBuilder.onSecondaryTap`.
    fn text_field_secondary_tap(&mut self, press: SecondaryTextPress) -> bool {
        let field = press.field;
        let Some(snapshot) = self.tree.text_field_input_geometry(field) else {
            return false;
        };
        // `delegate.selectionEnabled`.
        if !snapshot.traits.enable_interactive_selection
            || self.tree.text_field_builder_disables_selection(field)
            || !self.text_field_pointer_selection_enabled(field)
            || self.text_field_leaves_pointer_to_caller(field)
        {
            return false;
        }
        let previous = self.observed_editor_selection(field);
        let focused = self.focused == Some(field);
        let now = self.input_now();
        let show = match self.text_shortcut_platform {
            TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs => {
                if !press.on_selection || !focused {
                    self.text_field_select_word_at(field, press.position, now);
                }
                // `hideToolbar(); showToolbar();`
                true
            }
            TextShortcutPlatform::Android
            | TextShortcutPlatform::Linux
            | TextShortcutPlatform::Windows => {
                if !focused {
                    self.tree
                        .text_field_set_caret(field, press.position, false, now);
                }
                // `toggleToolbar()`.
                !press.menu_was_showing
            }
        };
        // A desktop native dictionary has no iOS/Android tap-selection
        // trigger. Only an opted-in misspelling intercepts secondary click;
        // ordinary context menus and mobile behavior stay unchanged.
        let spelling = show
            && !cfg!(target_arch = "wasm32")
            && matches!(
                self.text_shortcut_platform,
                TextShortcutPlatform::Linux
                    | TextShortcutPlatform::Windows
                    | TextShortcutPlatform::MacOs
            )
            && self
                .tree
                .text_field_position_at(field, press.position)
                .is_some_and(|(offset, _)| {
                    self.tree.text_field_native_misspelling_at(field, offset)
                });
        if spelling {
            self.tree
                .text_field_set_caret(field, press.position, false, now);
        }
        // Like Flutter requestKeyboard, this is internal focus: it must
        // not replace the selection made by the right-click with select-all.
        self.set_focus_with_external_selection(Some(field), false);
        self.report_editor_selection_delta(field, previous, SelectionChangedCause::Tap);
        if spelling && self.show_spell_check_suggestions_toolbar(field) {
            return true;
        }
        if let Some(menu) = self.tree.text_field_context_menu(field) {
            if show {
                self.present_editable_toolbar(
                    field,
                    &menu,
                    TextSelectionToolbarAnchors::at(press.position),
                );
            } else {
                menu.hide();
            }
        }
        self.frame_requested = true;
        true
    }

    /// Installs the native browser selection adapter for this view's canvas.
    pub fn set_browser_selection(&mut self, browser: Box<dyn incular_platform::BrowserSelection>) {
        self.clear_browser_selection_projection();
        self.browser_selection = Some(browser);
    }

    pub(super) fn clear_browser_selection_projection(&mut self) {
        if self.browser_selection_region.take().is_some()
            && let Some(browser) = &mut self.browser_selection
        {
            browser.clear();
        }
    }

    fn browser_owns_selectable_toolbar(&self) -> bool {
        cfg!(target_arch = "wasm32")
            && !matches!(
                self.text_target_platform,
                TargetPlatform::Android | TargetPlatform::Ios
            )
            && self
                .browser_selection
                .as_ref()
                .is_some_and(|browser| browser.menu_enabled())
    }

    /// `SelectableRegionState._handleRightClickDown`.
    fn selectable_text_right_click(
        &mut self,
        label: ElementId,
        position: Offset,
        toolbar_visible: bool,
    ) -> bool {
        let previous = self.last_selectable_secondary.replace(position);
        self.selectable_keyboard_edge = None;
        self.set_focus(Some(label));
        let menu = self.tree.selectable_text_context_menu(label);
        if self.browser_owns_selectable_toolbar() {
            if !self.tree.selectable_text_hit_is_selected(label, position) {
                self.tree.selectable_text_select_word_at(label, position);
            }
            let text = self
                .tree
                .selectable_text_selected_text(label)
                .unwrap_or_default();
            self.clear_browser_selection_projection();
            if !text.is_empty()
                && let Some(browser) = &mut self.browser_selection
            {
                browser.select_text(&text, position);
                self.browser_selection_region = self.tree.selectable_text_region(label);
            }
            if let Some(menu) = menu {
                menu.hide();
            }
            self.frame_requested = true;
            return true;
        }
        self.clear_browser_selection_projection();
        let hide = |runtime: &mut Self| {
            if let Some(menu) = &menu {
                menu.hide();
            }
            runtime.frame_requested = true;
            true
        };
        let on_selection = || {
            let (Some((_, selection, _)), Some(offset)) = (
                self.tree.selectable_text_editing_value(label),
                self.tree.selectable_text_position_at(label, position),
            ) else {
                return false;
            };
            !selection.is_collapsed() && selection.start() <= offset && offset <= selection.end()
        };
        match self.text_shortcut_platform {
            TextShortcutPlatform::Android | TextShortcutPlatform::Windows => {
                if !on_selection() {
                    self.tree
                        .selectable_text_set_selection(label, position, false);
                }
            }
            TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs => {
                if self.text_shortcut_platform == TextShortcutPlatform::MacOs
                    && previous == Some(position)
                    && toolbar_visible
                {
                    return hide(self);
                }
                // Flutter's paragraph ignores SelectWord inside an existing
                // selection. The region then keeps its other child ranges.
                if !self.tree.selectable_text_hit_is_selected(label, position) {
                    self.tree.selectable_text_select_word_at(label, position);
                }
            }
            TextShortcutPlatform::Linux => {
                if toolbar_visible {
                    return hide(self);
                }
                if !on_selection() {
                    self.tree
                        .selectable_text_set_selection(label, position, false);
                }
            }
        }
        if let Some(menu) = menu {
            let items = self.selectable_text_context_menu_items(label, position);
            if menu.show(TextSelectionToolbarAnchors::at(position), items) {
                self.active_selectable_toolbar = self.tree.selectable_text_region(label);
            }
        }
        self.frame_requested = true;
        true
    }

    /// `SelectableRegion.getSelectableButtonItems`: copy a selection, share
    /// it on native Android, and select all while there is content.
    fn selectable_text_context_menu_items(
        &mut self,
        label: ElementId,
        position: Offset,
    ) -> Vec<ContextMenuButtonItem> {
        let selected_text = self.tree.selectable_text_selected_text(label);
        let can_copy = selected_text.as_ref().is_some_and(|text| !text.is_empty());
        let can_select_all = self
            .tree
            .selectable_text_editing_value(label)
            .is_some_and(|(text, _, _)| !text.is_empty())
            || self.tree.selectable_keyboard_region(label) == Some(label);
        let platform = self.text_target_platform;
        let geometry = incular_widgets::SelectionGeometry {
            status: if can_copy {
                incular_widgets::SelectionStatus::Uncollapsed
            } else {
                incular_widgets::SelectionStatus::None
            },
            has_content: can_select_all,
            ..Default::default()
        };
        let dispatcher = self.dispatcher();
        let copy = {
            let dispatcher = dispatcher.clone();
            move || {
                dispatcher.dispatch(move |runtime: &mut Runtime| {
                    if let Some(text) = runtime.tree.selectable_text_selected_text(label)
                        && !text.is_empty()
                    {
                        runtime.clipboard.set_text(text);
                        // Flutter's Android and Fuchsia toolbar Copy
                        // clears the region; the keyboard Copy does not.
                        if runtime.text_shortcut_platform == TextShortcutPlatform::Android
                            && let Some(region) = runtime.tree.selectable_text_region(label)
                        {
                            runtime.clear_selectable_region_selection(region);
                            runtime.notify_selectable_region_completed(label);
                        }
                    }
                    runtime.frame_requested = true;
                });
            }
        };
        let share = {
            let dispatcher = dispatcher.clone();
            move || {
                dispatcher.dispatch(move |runtime: &mut Runtime| {
                    runtime.share_selectable_region(label);
                });
            }
        };
        let mut items = incular_widgets::SelectableRegion::get_selectable_button_items(
            &geometry,
            platform,
            copy,
            move || {
                dispatcher.dispatch(move |runtime: &mut Runtime| {
                    if runtime.select_all_in_selectable_region(label)
                        && !runtime.is_desktop_text_platform()
                    {
                        // Mobile retains the toolbar after Select All;
                        // the desktop action leaves it dismissed.
                        runtime.set_focus(Some(label));
                        runtime.show_selectable_region_handles(label);
                        runtime.show_selectable_touch_menu(label, position);
                    }
                    runtime.frame_requested = true;
                });
            },
            Some(share),
        );
        for item in &mut items {
            item.label = self.tree.context_menu_label_at(label, item.button_type());
        }
        if !self.process_text_actions.is_empty()
            && !cfg!(target_arch = "wasm32")
            && self.text_target_platform == TargetPlatform::Android
            && self.tree.selectable_text_has_region_selection(label)
            && let Some(text) = selected_text
        {
            let text: Rc<str> = text.into();
            for action in &self.process_text_actions {
                let dispatcher = self.dispatcher();
                let action_id: Rc<str> = action.id.as_str().into();
                let text = Rc::clone(&text);
                items.push(
                    ContextMenuButtonItem::new(
                        incular_widgets::ContextMenuButtonKind::ProcessText,
                        move || {
                            if !text.is_empty() {
                                let action_id = action_id.to_string();
                                let text = text.to_string();
                                dispatcher.dispatch(move |runtime: &mut Runtime| {
                                    runtime.request_region_process_text(label, action_id, text);
                                });
                            }
                        },
                    )
                    .label(action.label.clone()),
                );
            }
        }
        items
    }

    fn request_region_process_text(&mut self, label: ElementId, action_id: String, text: String) {
        let Some(region) = self.tree.selectable_text_region(label) else {
            return;
        };
        let token = NEXT_PROCESS_TEXT_TOKEN.next();
        self.pending_process_text
            .insert(token, PendingProcessText::Region(region));
        self.process_text_requests
            .push(incular_platform::ProcessTextRequest {
                token,
                action_id,
                text,
                read_only: true,
            });
        self.frame_requested = true;
    }

    fn share_selectable_region(&mut self, label: ElementId) {
        let Some(menu) = self.tree.selectable_text_context_menu(label) else {
            return;
        };
        if !menu.is_showing() {
            return;
        }
        let Some(text) = self
            .tree
            .selectable_text_selected_text(label)
            .filter(|text| !text.is_empty())
        else {
            return;
        };
        self.text_selection_actions
            .push(TextSelectionActionRequest {
                action: TextSelectionAction::Share,
                text,
            });
        self.tree.selectable_text_clear_selection(label);
        menu.hide();
        self.frame_requested = true;
    }

    /// Queries the word at a laid-out editable's signed UTF-16 position
    /// (Flutter `RenderEditable.getWordAtOffset`), without changing selection.
    ///
    /// Like Flutter, a negative effective offset asserts in debug builds
    /// unless the text is obscured. At or beyond the end, the result is an
    /// upstream caret; in non-debug builds invalid offsets fall back to
    /// the native end or web start with downstream affinity.
    #[must_use]
    pub fn editable_word_at_utf16_offset(
        &self,
        field: ElementId,
        offset: i64,
        affinity: TextAffinity,
    ) -> Option<FlutterTextSelection> {
        let geometry = self.tree.text_field_input_geometry(field)?;
        let text = self.tree.text_field_plain_text(field)?;
        let length = if text.is_ascii() {
            text.len()
        } else {
            text.encode_utf16().count()
        } as i64;
        if offset >= length {
            return Some(FlutterTextSelection {
                affinity: TextAffinity::Upstream,
                ..FlutterTextSelection::new(length, length)
            });
        }
        if geometry.obscure_text {
            return Some(FlutterTextSelection::new(0, length));
        }
        let effective = offset.saturating_sub(i64::from(affinity == TextAffinity::Upstream));
        debug_assert!(effective >= 0, "negative editable word position");
        if effective < 0 {
            let fallback = if cfg!(target_arch = "wasm32") {
                0
            } else {
                length
            };
            return Some(FlutterTextSelection::new(fallback, fallback));
        }
        let byte_at = |unit| {
            if text.is_ascii() {
                unit
            } else {
                incular_text::byte_offset_at_utf16_boundary(&text, unit)
            }
        };
        let word = word_range_for_character(
            &text,
            byte_at(offset as usize),
            byte_at(effective as usize),
            geometry.read_only,
            self.text_shortcut_platform,
        );
        let unit_at = |byte: usize| {
            (if text.is_ascii() {
                byte
            } else {
                text[..byte].encode_utf16().count()
            }) as i64
        };
        Some(FlutterTextSelection::new(
            unit_at(word.base),
            unit_at(word.extent),
        ))
    }

    /// `RenderEditable.selectWord` at a view point: Flutter's
    /// `getWordAtOffset` for the target platform.
    pub(super) fn text_field_select_word_at(
        &mut self,
        field: ElementId,
        point: Offset,
        now: Instant,
    ) -> bool {
        let Some((offset, affinity)) = self.tree.text_field_position_at(field, point) else {
            return false;
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return false;
        };
        let read_only = !self.tree.text_field_is_editable(field);
        let obscured = self.text_field_obscured(field);
        let platform = self.text_shortcut_platform;
        let (selection, affinity) = controller.with_value(|value| {
            word_at_offset(&value.text, offset, affinity, obscured, read_only, platform)
        });
        self.tree.text_field_select(field, selection, affinity, now)
    }

    /// `EditableTextState.contextMenuButtonItems` before attaching handlers.
    fn text_field_context_menu_button_types(
        &mut self,
        field: ElementId,
        pasteable: Option<bool>,
    ) -> Vec<ContextMenuButtonType> {
        use ContextMenuButtonType::{Copy, Cut, LookUp, Paste, SearchWeb, SelectAll, Share};
        use incular_widgets::ToolbarOptions;

        let Some(snapshot) = self.tree.text_field_input_geometry(field) else {
            return Vec::new();
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return Vec::new();
        };
        let read_only = snapshot.read_only || !snapshot.enabled;
        let obscured = snapshot.obscure_text;
        let can_select_all =
            snapshot.traits.enable_interactive_selection && !(read_only && obscured);
        let (legacy_controls, options) = self
            .tree
            .text_field_toolbar_policy(field)
            .unwrap_or_default();
        let (cut, copy, paste, select_all) = if legacy_controls {
            let options = options.unwrap_or_else(|| ToolbarOptions::for_field(read_only, obscured));
            (
                options.cut && !read_only && !obscured,
                options.copy && !obscured,
                options.paste && !read_only,
                options.select_all && can_select_all,
            )
        } else {
            let collapsed = snapshot.selection.is_collapsed();
            let text_len = controller.with_value(|value| value.text.len());
            let select_all = match self.text_shortcut_platform {
                TextShortcutPlatform::MacOs => false,
                TextShortcutPlatform::Ios => text_len > 0 && collapsed,
                TextShortcutPlatform::Android
                | TextShortcutPlatform::Linux
                | TextShortcutPlatform::Windows => {
                    text_len > 0
                        && !(snapshot.selection.start() == 0
                            && snapshot.selection.end() == text_len)
                }
            };
            let options = options
                .filter(|options| *options != ToolbarOptions::EMPTY)
                .unwrap_or_else(|| ToolbarOptions::for_field(false, false));
            (
                options.cut && !read_only && !obscured && !collapsed,
                options.copy && !obscured && !collapsed,
                options.paste
                    && !read_only
                    && pasteable.unwrap_or_else(|| self.clipboard.has_text()),
                options.select_all && can_select_all && select_all,
            )
        };
        let target = self.text_target_platform;
        let adaptive = !legacy_controls
            && options.is_none_or(|options| options == ToolbarOptions::EMPTY)
            && matches!(target, TargetPlatform::Ios | TargetPlatform::Android)
            && !obscured
            && controller.with_value(|value| {
                adaptive_selected_text(&value.text, value.selection.range().as_range()).is_some()
            });
        let android = adaptive && target == TargetPlatform::Android;
        let ios = adaptive && target == TargetPlatform::Ios;
        let live_text = !legacy_controls && self.can_start_live_text_input(field);
        [
            (Cut, cut),
            (Copy, copy),
            (Paste, paste),
            (Share, android),
            (SelectAll, select_all),
            (LookUp, ios),
            (SearchWeb, ios),
            (Share, ios),
            (ContextMenuButtonType::LiveTextInput, live_text),
        ]
        .into_iter()
        .filter_map(|(kind, enabled)| enabled.then_some(kind))
        .collect()
    }

    fn can_start_live_text_input(&self, field: ElementId) -> bool {
        !cfg!(target_arch = "wasm32")
            && !self.browser_text_input
            && self.text_target_platform == TargetPlatform::Ios
            && self.live_text_start.is_some()
            && self.focused == Some(field)
            && self.active_flutter_editable_client().is_some()
            && self
                .tree
                .text_field_input_geometry(field)
                .is_some_and(|snapshot| {
                    snapshot.enabled
                        && !snapshot.read_only
                        && !snapshot.obscure_text
                        && snapshot.selection.is_collapsed()
                })
    }

    fn start_live_text_input(&mut self, field: ElementId) {
        if !self.can_start_live_text_input(field) {
            return;
        }
        let (Some(start), Some(client)) = (
            self.live_text_start.clone(),
            self.active_flutter_editable_client(),
        ) else {
            return;
        };
        self.hide_editable_text_toolbar(field, false);
        let dispatcher = self.dispatcher();
        use incular_animation::scheduler::{Priority, schedule_async_task};
        drop(schedule_async_task(
            move || async move {
                if let Err(message) = start(client).await {
                    dispatcher.dispatch(move |runtime: &mut Runtime| {
                        runtime.report_editing_callback_error(
                            incular_widgets::TextEditingCallbackError {
                                callback: incular_widgets::TextEditingCallback::LiveTextInput,
                                message: format!("while starting Live Text input: {message}"),
                            },
                        );
                    });
                }
            },
            Priority::ANIMATION,
        ));
    }

    fn adaptive_text_menu_label(&self, field: ElementId, kind: ContextMenuButtonType) -> String {
        self.tree
            .context_menu_label_at(field, kind)
            .or_else(|| kind.default_label().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Builds just the buttons explicitly selected by the mounted editor's
    /// legacy `ToolbarOptions`, without opening a toolbar or moving focus.
    /// Unset or empty options return `None`, allowing an adaptive fallback;
    /// nonempty options whose actions are unavailable return an empty list.
    pub fn editable_button_items_for_toolbar_options(
        &mut self,
        field: ElementId,
    ) -> Option<Vec<ContextMenuButtonItem>> {
        let (_, options) = self.tree.text_field_toolbar_policy(field)?;
        if options? == incular_widgets::ToolbarOptions::EMPTY {
            return None;
        }
        Some(self.text_field_context_menu_items(field, None))
    }

    fn text_field_context_menu_items(
        &mut self,
        field: ElementId,
        pasteable: Option<bool>,
    ) -> Vec<ContextMenuButtonItem> {
        let dispatcher = self.dispatcher();
        let mut items: Vec<_> = self
            .text_field_context_menu_button_types(field, pasteable)
            .into_iter()
            .filter_map(|button_type| {
                let dispatcher = dispatcher.clone();
                if button_type == ContextMenuButtonType::LiveTextInput {
                    return Some(ContextMenuButtonItem::new(button_type, move || {
                        dispatcher.dispatch(move |runtime: &mut Runtime| {
                            runtime.start_live_text_input(field);
                        });
                    }));
                }
                let intent = match button_type {
                    ContextMenuButtonType::Cut => TextIntent::Cut,
                    ContextMenuButtonType::Copy => TextIntent::Copy,
                    ContextMenuButtonType::Paste => TextIntent::Paste,
                    ContextMenuButtonType::SelectAll => TextIntent::SelectAll,
                    _ => {
                        let action = match button_type {
                            ContextMenuButtonType::LookUp => TextSelectionAction::LookUp,
                            ContextMenuButtonType::SearchWeb => TextSelectionAction::SearchWeb,
                            ContextMenuButtonType::Share => TextSelectionAction::Share,
                            _ => return None,
                        };
                        let controller = self.tree.text_controller(field)?;
                        let item = ContextMenuButtonItem::new(button_type, move || {
                            let text = controller.with_value(|value| {
                                adaptive_selected_text(
                                    &value.text,
                                    value.selection.range().as_range(),
                                )
                                .map(str::to_owned)
                            });
                            let Some(text) = text else {
                                return;
                            };
                            dispatcher.dispatch(move |runtime: &mut Runtime| {
                                runtime.run_adaptive_text_menu_action(field, action, text);
                            });
                        });
                        return Some(item.label(self.adaptive_text_menu_label(field, button_type)));
                    }
                };
                let mut item = ContextMenuButtonItem::new(button_type, move || {
                    dispatcher.dispatch(move |runtime: &mut Runtime| {
                        runtime.run_text_menu_intent(field, intent);
                    });
                });
                item.label = self.tree.context_menu_label_at(field, button_type);
                Some(item)
            })
            .collect();
        if !self.process_text_actions.is_empty()
            && !cfg!(target_arch = "wasm32")
            && self.text_target_platform == TargetPlatform::Android
            && self
                .tree
                .text_field_toolbar_policy(field)
                .is_some_and(|(legacy, _)| !legacy)
            && let Some(snapshot) = self.tree.text_field_input_geometry(field)
            && snapshot.enabled
            && !snapshot.obscure_text
            && !snapshot.selection.is_collapsed()
            && let Some(controller) = self.tree.text_controller(field)
            && controller.selection_if_set().is_some()
            && let Some(menu) = self.tree.text_field_context_menu(field)
        {
            let revision = controller.editing_revision();
            let controller_id = controller.editing_identity();
            for action in &self.process_text_actions {
                let dispatcher = dispatcher.clone();
                let action_id: Rc<str> = action.id.as_str().into();
                let menu = Rc::downgrade(&menu);
                items.push(
                    ContextMenuButtonItem::new(
                        incular_widgets::ContextMenuButtonKind::ProcessText,
                        move || {
                            let Some(presentation) =
                                menu.upgrade().and_then(|menu| menu.editable_presentation())
                            else {
                                return;
                            };
                            let action_id = action_id.to_string();
                            dispatcher.dispatch(move |runtime: &mut Runtime| {
                                runtime.request_editable_process_text(
                                    field,
                                    controller_id,
                                    revision,
                                    presentation,
                                    action_id,
                                );
                            });
                        },
                    )
                    .label(action.label.clone()),
                );
            }
        }
        items
    }

    fn request_editable_process_text(
        &mut self,
        field: ElementId,
        controller_id: u64,
        revision: u64,
        presentation: u64,
        action_id: String,
    ) {
        let Some(controller) = self.tree.text_controller(field) else {
            return;
        };
        if self.focused != Some(field)
            || controller.editing_identity() != controller_id
            || controller.editing_revision() != revision
            || self
                .tree
                .text_field_input_geometry(field)
                .is_none_or(|snapshot| !snapshot.enabled || snapshot.obscure_text)
            || !self
                .process_text_actions
                .iter()
                .any(|action| action.id == action_id)
            || self
                .tree
                .text_field_context_menu(field)
                .and_then(|menu| menu.editable_presentation())
                != Some(presentation)
        {
            return;
        }
        let Some(text) = controller.with_value(|value| {
            value
                .text
                .get(value.selection.range().as_range())
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        }) else {
            return;
        };
        let read_only = !self.tree.text_field_is_editable(field);
        let token = NEXT_PROCESS_TEXT_TOKEN.next();
        self.pending_process_text.insert(
            token,
            PendingProcessText::Editor {
                field,
                controller_id,
                revision,
                presentation,
                read_only,
            },
        );
        self.process_text_requests
            .push(incular_platform::ProcessTextRequest {
                token,
                action_id,
                text,
                read_only,
            });
        self.frame_requested = true;
    }

    fn run_adaptive_text_menu_action(
        &mut self,
        field: ElementId,
        action: TextSelectionAction,
        text: String,
    ) {
        if self.focused != Some(field) || self.text_field_obscured(field) {
            return;
        }
        if self.tree.text_controller(field).is_some_and(|controller| {
            controller.with_value(|value| {
                adaptive_selected_text(&value.text, value.selection.range().as_range())
                    == Some(text.as_str())
            })
        }) {
            self.text_selection_actions
                .push(TextSelectionActionRequest { action, text });
        }
    }

    /// Whether the mounted editor can use the native context menu instead
    /// of the in-widget toolbar. The feature is exposed by capable iOS hosts.
    #[must_use]
    pub fn supports_system_context_menu_for_field(&self, field: ElementId) -> bool {
        !cfg!(target_arch = "wasm32")
            && !self.browser_text_input
            && self.text_target_platform == incular_config::TargetPlatform::Ios
            && self.tree.system_context_menu_field_eligible(field)
    }

    /// Builds the focused editor's native menu only if the mounted field
    /// and effective host capability support it. A rejected request leaves
    /// the selection, focus and menu ownership unchanged.
    ///
    /// `None` chooses the editor defaults. A supplied list uses that exact
    /// order; an empty list opts out without a platform request. The lower
    /// level menu builders remain available for replaying platform messages.
    pub fn show_focused_system_context_menu_checked(
        &mut self,
        menus: &mut incular_platform::SystemContextMenus,
        controller: &incular_platform::SystemContextMenuController,
        items: Option<Vec<incular_platform::SystemContextMenuItem>>,
    ) -> Result<
        Option<incular_platform::SystemContextMenuCommand>,
        incular_platform::CheckedSystemContextMenuError,
    > {
        if items.as_ref().is_some_and(Vec::is_empty) {
            return Ok(None);
        }
        let (field, client, rect) = self.checked_system_context_menu_target()?;
        let items = items.unwrap_or_else(|| self.default_system_context_menu_items(field));
        Ok(menus.show_with_items(controller, Some(client), rect, items)?)
    }

    /// Builds the focused editor's menu from ordered item requests. Missing
    /// titles come from that editor's current localizations; supplied titles
    /// (including empty ones) and system-owned items are preserved exactly.
    pub fn show_focused_system_context_menu_with_requests(
        &self,
        menus: &mut incular_platform::SystemContextMenus,
        controller: &incular_platform::SystemContextMenuController,
        requests: Vec<incular_platform::SystemContextMenuItemRequest>,
    ) -> Result<
        Option<incular_platform::SystemContextMenuCommand>,
        incular_platform::CheckedSystemContextMenuError,
    > {
        if requests.is_empty() {
            return Ok(None);
        }
        let (field, client, rect) = self.checked_system_context_menu_target()?;
        let items = self.resolve_system_context_menu_requests(field, requests);
        Ok(menus.show_with_items(controller, Some(client), rect, items)?)
    }

    /// Resolves item requests against `field`'s localizations: missing Look
    /// Up, Search Web and Share titles get the field's labels.
    fn resolve_system_context_menu_requests(
        &self,
        field: ElementId,
        requests: Vec<incular_platform::SystemContextMenuItemRequest>,
    ) -> Vec<incular_platform::SystemContextMenuItem> {
        use incular_platform::{
            SystemContextMenuItem as Item, SystemContextMenuItemRequest as Request,
        };
        let label = |kind| self.adaptive_text_menu_label(field, kind);
        requests
            .into_iter()
            .map(|request| match request {
                Request::Exact(item) => item,
                Request::LocalizedLookUp => Item::LookUp(label(ContextMenuButtonType::LookUp)),
                Request::LocalizedSearchWeb => {
                    Item::SearchWeb(label(ContextMenuButtonType::SearchWeb))
                }
                Request::LocalizedShare => Item::Share(label(ContextMenuButtonType::Share)),
            })
            .collect()
    }

    /// The items the open native menu shows for `field`: a mounted
    /// `SystemContextMenu` widget's own list, or the editor defaults.
    fn system_context_menu_items(
        &mut self,
        field: ElementId,
    ) -> Vec<incular_platform::SystemContextMenuItem> {
        let requested = self
            .mounted_system_context_menu
            .as_ref()
            .and_then(|state| state.widget.as_ref())
            .and_then(|widget| widget.items.clone());
        match requested {
            Some(requests) => self.resolve_system_context_menu_requests(field, requests),
            None => self.default_system_context_menu_items(field),
        }
    }

    /// Flutter `SystemContextMenu`: follows the widget a focused field's
    /// context-menu builder mounted. A newly mounted (or changed) widget
    /// shows its menu; an unmounted one hides it. Selection changes then
    /// move the open menu through [`Self::sync_mounted_system_context_menu`].
    fn sync_system_context_menu_widget(&mut self) {
        let request = self.focused.and_then(|field| {
            let request = self
                .tree
                .text_field_toolbar_state(field)?
                .system_context_menu_request()?;
            Some((field, request))
        });
        let current = self
            .mounted_system_context_menu
            .as_ref()
            .and_then(|state| state.widget.as_ref());
        let Some((field, request)) = request else {
            if current.is_some() {
                let state = self.mounted_system_context_menu.as_mut().unwrap();
                state.widget = None;
                state.close();
            }
            return;
        };
        if current == Some(&request) {
            return;
        }
        let state = self
            .mounted_system_context_menu
            .get_or_insert_with(Default::default);
        state.close();
        let show = request.items.as_ref().is_none_or(|items| !items.is_empty());
        state.widget = Some(request);
        // An empty list mounts without a menu; so does a field the host
        // cannot show one for.
        let Ok((target, client, _)) = self.checked_system_context_menu_target() else {
            return;
        };
        if !show || target != field {
            return;
        }
        let state = self.mounted_system_context_menu.as_mut().unwrap();
        state.owner = Some((
            MountedTextInputConnection { client, target },
            SystemContextMenuController::new(),
        ));
    }

    fn checked_system_context_menu_target(
        &self,
    ) -> Result<
        (
            ElementId,
            incular_platform::TextInputClientId,
            incular_core::Rect,
        ),
        incular_platform::CheckedSystemContextMenuError,
    > {
        let target = self.focused_system_context_menu_target()?;
        if !self.supports_system_context_menu_for_field(target.0) {
            return Err(incular_platform::CheckedSystemContextMenuError::Unsupported);
        }
        Ok(target)
    }

    /// Opens the focused editor's native toolbar and follows the same input
    /// connection on subsequent frames. Hosts deliver the queued platform
    /// commands after laying out the view.
    pub fn show_mounted_system_context_menu(
        &mut self,
    ) -> Result<(), CheckedSystemContextMenuError> {
        let (target, client, rect) = self.checked_system_context_menu_target()?;
        let controller = self
            .tree
            .text_controller(target)
            .ok_or(SystemContextMenuError::NoTextInput)?;
        let items = self.default_system_context_menu_items(target);
        let state = self
            .mounted_system_context_menu
            .get_or_insert_with(Default::default);
        state.widget = None;
        if state
            .owner
            .as_ref()
            .is_some_and(|(old, _)| old.client != client || old.target != target)
        {
            state.close();
        }
        let (_, owner) = state.owner.get_or_insert_with(|| {
            (
                MountedTextInputConnection { client, target },
                SystemContextMenuController::new(),
            )
        });
        if !items.is_empty() {
            state.commands.extend(
                state
                    .menus
                    .show_with_items(owner, Some(client), rect, items)?,
            );
        }
        state.watch(controller, self.scheduler.borrow().visual_update_notifier());
        self.frame_requested = true;
        Ok(())
    }

    pub(super) fn sync_mounted_system_context_menu(&mut self) {
        self.sync_system_context_menu_widget();
        let Some(connection) = self
            .mounted_system_context_menu
            .as_ref()
            .and_then(|state| state.owner.as_ref().map(|(connection, _)| *connection))
        else {
            return;
        };
        if self.focused != Some(connection.target)
            || !self.text_input_client.is_some_and(|current| {
                current.client == connection.client && current.target == connection.target
            })
            || !self.supports_system_context_menu_for_field(connection.target)
        {
            self.hide_mounted_system_context_menu();
            return;
        }
        let Some(controller) = self.tree.text_controller(connection.target) else {
            self.hide_mounted_system_context_menu();
            return;
        };
        let rect = self.tree.editable_selection_menu_rect(connection.target);
        let items = rect.map(|_| self.system_context_menu_items(connection.target));
        let state = self.mounted_system_context_menu.as_mut().unwrap();
        state.watch(controller, self.scheduler.borrow().visual_update_notifier());
        if let (Some(rect), Some(items)) = (rect, items)
            && !items.is_empty()
        {
            let (_, owner) = state.owner.as_ref().unwrap();
            match state
                .menus
                .show_with_items(owner, Some(connection.client), rect, items)
            {
                Ok(command) => state.commands.extend(command),
                Err(error) => {
                    tracing::debug!(%error, "could not update mounted system context menu")
                }
            }
        }
    }

    pub(super) fn retire_system_context_menu_for_host_change(&mut self) {
        let Some(state) = self.mounted_system_context_menu.as_mut() else {
            return;
        };
        let queued = state.commands.len();
        state.close();
        if state.commands.len() != queued {
            // The previous native host can drain its dismissal at handoff,
            // even if the retained editor had nothing else to redraw.
            self.request_frame();
        }
    }

    /// Closes the runtime-owned toolbar without modifying the editor selection.
    pub fn hide_mounted_system_context_menu(&mut self) {
        if let Some(state) = self.mounted_system_context_menu.as_mut() {
            state.close();
        }
    }

    /// Returns only the commands for the runtime-owned toolbar, in wire order.
    pub fn take_system_context_menu_commands(&mut self) -> Vec<SystemContextMenuCommand> {
        self.mounted_system_context_menu
            .as_mut()
            .map_or_else(Vec::new, |state| std::mem::take(&mut state.commands))
    }

    /// Handles inbound platform messages routed to this toolbar. Other platform
    /// methods return false. System dismissal does not echo a hide command.
    pub fn handle_mounted_system_context_menu_message(
        &mut self,
        payload: &[u8],
    ) -> Result<bool, SystemContextMenuError> {
        let Some(state) = self.mounted_system_context_menu.as_mut() else {
            return SystemContextMenus::default().handle_platform_message(payload);
        };
        let handled = state.menus.handle_platform_message(payload)?;
        if handled {
            self.retire_dismissed_system_context_menu();
        }
        Ok(handled)
    }

    /// The host's own menu went away without being asked to.
    pub fn system_context_menu_dismissed(&mut self) {
        if let Some(state) = self.mounted_system_context_menu.as_mut()
            // A menu the runtime hid itself is reported too.
            && state.menus.dismissed_by_system().is_ok()
        {
            self.retire_dismissed_system_context_menu();
        }
    }

    /// Runs a custom item of the host's menu.
    pub fn perform_system_context_menu_action(
        &mut self,
        id: &str,
    ) -> Result<(), SystemContextMenuError> {
        self.mounted_system_context_menu
            .as_ref()
            .ok_or(SystemContextMenuError::NoVisibleMenu)?
            .menus
            .perform_action(id)?;
        self.frame_requested = true;
        Ok(())
    }

    fn retire_dismissed_system_context_menu(&mut self) {
        let Some(state) = self.mounted_system_context_menu.as_mut() else {
            return;
        };
        let dismissed = state
            .owner
            .as_ref()
            .filter(|(_, owner)| !state.menus.is_visible(owner))
            .map(|(connection, _)| connection.target);
        if let Some(field) = dismissed {
            state.close();
            // Flutter `SystemContextMenu.onSystemHide`: the widget's field
            // hides its toolbar, which unmounts the widget.
            if state.widget.is_some() {
                self.hide_text_field_toolbar_only(field);
            }
        }
    }

    /// Queries the focused text editor's default system menu and builds its
    /// platform command. This does not open an in-widget toolbar or move focus.
    /// Use [Self::show_focused_system_context_menu_checked] to enforce
    /// the editor's effective host capability before building a command.
    pub fn show_focused_system_context_menu(
        &mut self,
        menus: &mut incular_platform::SystemContextMenus,
        controller: &incular_platform::SystemContextMenuController,
    ) -> Result<
        Option<incular_platform::SystemContextMenuCommand>,
        incular_platform::SystemContextMenuError,
    > {
        let (field, client, rect) = self.focused_system_context_menu_target()?;
        let items = self.default_system_context_menu_items(field);
        menus.show_with_items(controller, Some(client), rect, items)
    }

    fn default_system_context_menu_items(
        &mut self,
        field: ElementId,
    ) -> Vec<incular_platform::SystemContextMenuItem> {
        use incular_platform::SystemContextMenuItem;
        let kinds = self.text_field_context_menu_button_types(field, None);
        let label = |kind| self.adaptive_text_menu_label(field, kind);
        kinds
            .into_iter()
            .filter_map(|kind| {
                Some(match kind {
                    ContextMenuButtonType::Cut => SystemContextMenuItem::Cut,
                    ContextMenuButtonType::Copy => SystemContextMenuItem::Copy,
                    ContextMenuButtonType::Paste => SystemContextMenuItem::Paste,
                    ContextMenuButtonType::SelectAll => SystemContextMenuItem::SelectAll,
                    ContextMenuButtonType::LookUp => SystemContextMenuItem::LookUp(label(kind)),
                    ContextMenuButtonType::SearchWeb => {
                        SystemContextMenuItem::SearchWeb(label(kind))
                    }
                    ContextMenuButtonType::Share => SystemContextMenuItem::Share(label(kind)),
                    ContextMenuButtonType::LiveTextInput => SystemContextMenuItem::LiveText,
                    _ => return None,
                })
            })
            .collect()
    }

    /// Builds a system menu anchored to the focused field's live selection,
    /// using exactly the supplied items instead of the editor defaults.
    ///
    /// An empty list emits no command. Widget integrations should first
    /// check [Self::supports_system_context_menu_for_field].
    pub fn show_focused_system_context_menu_with_items(
        &self,
        menus: &mut incular_platform::SystemContextMenus,
        controller: &incular_platform::SystemContextMenuController,
        items: Vec<incular_platform::SystemContextMenuItem>,
    ) -> Result<
        Option<incular_platform::SystemContextMenuCommand>,
        incular_platform::SystemContextMenuError,
    > {
        if items.is_empty() {
            return Ok(None);
        }
        let (_, client, rect) = self.focused_system_context_menu_target()?;
        menus.show_with_items(controller, Some(client), rect, items)
    }

    fn focused_system_context_menu_target(
        &self,
    ) -> Result<
        (
            ElementId,
            incular_platform::TextInputClientId,
            incular_core::Rect,
        ),
        incular_platform::SystemContextMenuError,
    > {
        use incular_platform::SystemContextMenuError;
        let connection = self
            .text_input_client
            .filter(|connection| Some(connection.target) == self.focused)
            .ok_or(SystemContextMenuError::NoTextInput)?;
        let rect = self
            .tree
            .editable_selection_menu_rect(connection.target)
            .ok_or(SystemContextMenuError::InvalidTarget)?;
        Ok((connection.target, connection.client, rect))
    }

    /// Runs a context menu button's intent on its field, which may have
    /// been rebuilt or removed since the menu opened.
    fn run_text_menu_intent(&mut self, field: ElementId, intent: TextIntent) {
        let cause = SelectionChangedCause::Toolbar;
        match intent {
            TextIntent::Copy => {
                let _ = self.copy_text_selection(field, cause);
                return;
            }
            TextIntent::Cut => {
                let _ = self.cut_text_selection(field, cause);
                return;
            }
            TextIntent::Paste => {
                let _ = self.paste_text_selection(field, cause);
                return;
            }
            TextIntent::SelectAll => {
                let _ = self.select_all_text(field, cause);
                return;
            }
            _ => {}
        }
        let Some(controller) = self.tree.text_controller(field) else {
            return;
        };
        let editable = self.tree.text_field_is_editable(field);
        let previous = self.observed_editor_selection(field);
        let _notifications = previous
            .is_some()
            .then(|| controller.batch_user_edit_notifications());
        if self.run_text_intent(field, &controller, intent, editable) {
            self.report_editor_selection_delta(field, previous, SelectionChangedCause::Toolbar);
            controller.reset_caret(self.input_now());
        }
        self.frame_requested = true;
    }

    /// Presents the configured spell-check suggestion toolbar for the
    /// caret in a focused editor. This does not impose Material or Cupertino
    /// styling. A retained button cannot apply after the value changes.
    #[must_use]
    pub fn show_spell_check_suggestions_toolbar(&mut self, field: ElementId) -> bool {
        if self.focused != Some(field) || cfg!(target_arch = "wasm32") {
            return false;
        }
        let Some(menu) = self.tree.text_field_spell_check_toolbar(field) else {
            return false;
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return false;
        };
        let Some(selection) = controller.selection_if_set() else {
            return false;
        };
        let Some(span) = self
            .tree
            .text_field_suggestion_span_at_cursor_index(field, selection.extent)
        else {
            return false;
        };
        let range = TextRange::new(span.range.start, span.range.end);
        if range.is_empty() || !controller.with_value(|value| range.is_valid_for(&value.text)) {
            return false;
        }
        let Some(snapshot) = self.tree.text_field_input_geometry(field) else {
            return false;
        };
        let content_revision = controller.revisions().0;
        let collapse_selection = self.tree.text_field_collapses_suggestion_selection(field);
        let apply_controller = controller.clone();
        let apply = move |replacement: String| {
            let controller = apply_controller.clone();
            move || {
                if controller.revisions().0 != content_revision
                    || controller.selection_if_set() != Some(selection)
                {
                    return;
                }
                if collapse_selection {
                    let _ = controller.replace_range_as_user_edit_and_collapse(range, &replacement);
                } else {
                    let _ = controller.replace_range_as_user_edit(range, &replacement);
                }
            }
        };
        let mut extras = Vec::new();
        if self.tree.text_field_offers_suggestion_delete(field) {
            extras.push(ContextMenuButtonItem::new(
                ContextMenuButtonType::Delete,
                apply(String::new()),
            ));
        }
        extras.extend(
            self.tree
                .text_field_spell_word_buttons(field, &controller, &span),
        );
        let buttons = span
            .suggestions
            .iter()
            .map(|suggestion| {
                ContextMenuButtonItem::custom(suggestion.clone(), apply(suggestion.clone()))
            })
            .chain(extras.iter().cloned())
            .collect::<Vec<_>>();
        let anchors = self.text_field_spell_menu_anchors(field, snapshot.caret_rect.origin);
        self.hide_text_field_handles(field);
        self.frame_requested = true;
        // Older Flutter/custom providers already supplied the suggestions.
        // Native lazy providers show the existing dictionary actions first.
        if !self.tree.text_field_lazy_spell_suggestions(field) {
            return menu.show_spell_check(anchors, buttons, span);
        }
        if !menu.show_spell_check(anchors, buttons, span.clone()) {
            return false;
        }
        let Some((presentation, cancelled)) = menu.begin_spell_suggestions() else {
            return true;
        };
        let weak = Rc::downgrade(&menu);
        let token = cancelled.clone();
        let mut answer_span = span.clone();
        let requested = self.tree.text_field_request_spell_suggestions(
            field,
            &controller,
            &span,
            cancelled,
            Box::new(move |answer| {
                let (Ok(suggestions), Some(menu)) = (answer, weak.upgrade()) else {
                    return;
                };
                if token.load(std::sync::atomic::Ordering::Acquire)
                    || menu.spell_presentation() != Some(presentation)
                {
                    return;
                }
                answer_span.suggestions = suggestions;
                let buttons = answer_span
                    .suggestions
                    .iter()
                    .map(|suggestion| {
                        ContextMenuButtonItem::custom(suggestion.clone(), apply(suggestion.clone()))
                    })
                    .chain(extras)
                    .collect();
                // Rewrap the raw extra buttons for the new incarnation, never
                // reuse the old menu's presentation-bound wrappers.
                if menu.show_spell_check(anchors, buttons, answer_span) {
                    incular_widgets::internal::schedule_frame();
                }
            }),
        );
        // A failed request leaves the immediately usable Learn/Ignore actions
        // visible; the menu presentation still owns the cancellation token.
        let _ = requested;
        true
    }

    /// Shows or moves a configured editor magnifier at a point in the view.
    /// This is independent of handle visibility and does not change focus.
    pub fn show_editable_magnifier(&mut self, field: ElementId, position: Offset) -> bool {
        if !self.tree.text_field_has_magnifier(field) {
            return false;
        }
        self.hide_text_field_toolbar_only(field);
        let changed = self
            .tree
            .update_text_field_magnifier(field, position, position);
        self.frame_requested |= changed;
        changed
    }

    /// Dismisses the editor magnifier without changing selection or focus.
    pub fn hide_editable_magnifier(&mut self, field: ElementId) -> bool {
        let changed = self.tree.hide_text_field_magnifier(field);
        self.frame_requested |= changed;
        changed
    }

    fn should_magnify_long_press(&self, field: ElementId, touch: bool) -> bool {
        touch
            && self.focused == Some(field)
            && matches!(
                self.text_shortcut_platform,
                TextShortcutPlatform::Android | TextShortcutPlatform::Ios
            )
    }

    /// Closes the field's touch toolbar and selection handles, as Flutter's
    /// keyboard edits do through `hideToolbar`, and a mouse press does.
    pub(super) fn hide_text_field_overlays(&mut self, field: ElementId) {
        self.hide_text_field_handles(field);
        self.frame_requested |= self.tree.hide_text_field_magnifier(field);
        if let Some(menu) = self.tree.text_field_toolbar_state(field)
            && menu.hide()
        {
            self.frame_requested = true;
        }
    }
}

/// `RenderEditable.getWordAtOffset`.
pub(super) fn word_at_offset(
    text: &str,
    offset: usize,
    affinity: TextAffinity,
    obscured: bool,
    read_only: bool,
    platform: TextShortcutPlatform,
) -> (TextSelection, TextAffinity) {
    if offset >= text.len() {
        return (TextSelection::collapsed(text.len()), TextAffinity::Upstream);
    }
    if obscured {
        return (TextSelection::new(0, text.len()), affinity);
    }
    let effective = word_character_offset(text, offset, affinity);
    (
        word_range_for_character(text, offset, effective, read_only, platform),
        affinity,
    )
}

fn word_range_for_character(
    text: &str,
    offset: usize,
    effective: usize,
    read_only: bool,
    platform: TextShortcutPlatform,
) -> TextSelection {
    let (start, end) = word_boundary_at(text, effective);
    let whitespace_at = |index: usize| {
        text[index..]
            .chars()
            .next()
            .is_some_and(is_layout_whitespace)
    };
    if effective > 0 && whitespace_at(effective) {
        let previous = previous_word(text, start);
        match platform {
            TextShortcutPlatform::Ios => {
                return match previous {
                    None => match next_word(text, start) {
                        None => TextSelection::collapsed(offset),
                        Some((_, next_end)) => TextSelection::new(offset, next_end),
                    },
                    Some((previous_start, _)) => TextSelection::new(previous_start, offset),
                };
            }
            TextShortcutPlatform::Android if read_only => {
                return match previous {
                    None => {
                        let next = text[offset..]
                            .chars()
                            .next()
                            .map_or(offset, |c| offset + c.len_utf8());
                        TextSelection::new(offset, next)
                    }
                    Some((previous_start, _)) => TextSelection::new(previous_start, offset),
                };
            }
            _ => {}
        }
    }
    TextSelection::new(start, end)
}

/// The engine resolves an upstream caret against the preceding character,
/// not against the next word or the newline at the same byte offset.
fn word_character_offset(text: &str, offset: usize, affinity: TextAffinity) -> usize {
    let offset = text.floor_char_boundary(offset.min(text.len()));
    match affinity {
        TextAffinity::Upstream => text[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index),
        TextAffinity::Downstream => offset,
    }
}

fn only_whitespace(text: &str, start: usize, end: usize) -> bool {
    text[start..end].chars().all(is_layout_whitespace)
}

/// `RenderEditable._getNextWord`.
fn next_word(text: &str, mut offset: usize) -> Option<(usize, usize)> {
    loop {
        let (start, end) = word_boundary_at(text, offset);
        if start == end {
            return None;
        }
        if !only_whitespace(text, start, end) {
            return Some((start, end));
        }
        offset = end;
    }
}

/// `RenderEditable._getPreviousWord`.
fn previous_word(text: &str, offset: usize) -> Option<(usize, usize)> {
    let mut offset = offset as isize;
    while offset >= 0 {
        let (start, end) = word_boundary_at(text, offset as usize);
        if start == end {
            return None;
        }
        if !only_whitespace(text, start, end) {
            return Some((start, end));
        }
        offset = start as isize - 1;
        while offset > 0 && !text.is_char_boundary(offset as usize) {
            offset -= 1;
        }
    }
    None
}

#[derive(Clone, Copy)]
enum SelectableTapUnit {
    Word(incular_text::TextSelection),
    Paragraph(incular_text::TextSelection),
}

/// A mouse click series is local to the selection region and input device,
/// not tied to the first text box when the pointer crosses into another.
#[derive(Clone, Copy)]
pub(super) struct SelectableTapRun {
    area: ElementId,
    anchor: ElementId,
    device: u64,
    pub(super) kind: PointerDeviceKind,
    down: Offset,
    last_up: Option<Instant>,
    count: u32,
    effective: u32,
    unit: Option<SelectableTapUnit>,
    dragged: bool,
    deferred: bool,
    delayed_word: bool,
}

/// One mouse selection stream owns a viewport motion bracket. A stale
/// attachment or an app-originated scroll takeover ends this driver.
pub(super) struct SelectionEdgeScroll {
    owner: ElementId,
    attachment: u64,
    position: Offset,
    at: Instant,
    activity: incular_scroll::OwnedActivity,
}

pub(super) struct SelectableSpanPress {
    pub(super) label: ElementId,
    pub(super) position: Offset,
    pub(super) device: u64,
    pub(super) menu_was_showing: bool,
}

#[derive(Clone, Copy)]
pub(super) struct SelectableRegionHandleDrag {
    stream: (u64, u64),
    region: ElementId,
    kind: PointerDeviceKind,
    admitted: bool,
    last_point: Offset,
    moves_anchor: bool,
    down: Offset,
    origin: incular_widgets::TextSelectionHandle,
    scroll_owner: Option<ElementId>,
    moved: bool,
}

// Flutter's _SelectionHandleOverlay pan recognizes these devices,
// independently of the wider device set used for text long presses.
fn selection_handle_accepts_device(kind: PointerDeviceKind) -> bool {
    matches!(
        kind,
        PointerDeviceKind::Touch | PointerDeviceKind::Stylus | PointerDeviceKind::Unknown
    )
}

impl Runtime {
    pub(super) fn notify_selectable_region_completed(&self, label: ElementId) {
        if let Some(notifier) = self.tree.selectable_region_status_notifier(label) {
            notifier.mark_changing();
            notifier.finalize();
        }
    }

    pub(super) fn select_all_in_selectable_region(&mut self, target: ElementId) -> bool {
        let Some(region) = self.tree.selectable_keyboard_region(target) else {
            return self.tree.selectable_text_select_all(target);
        };
        self.clear_selectable_region_selection(region);
        let selected = self.tree.selectable_text_select_all(region);
        if selected {
            self.notify_selectable_region_completed(region);
        }
        selected
    }

    pub(super) fn selectable_region_handle_hit(
        &self,
        point: Offset,
        kind: PointerDeviceKind,
    ) -> Option<(ElementId, TextSelectionHandleEndpoint)> {
        if !selection_handle_accepts_device(kind) {
            return None;
        }
        let region = self.active_selectable_handles?;
        let endpoint = self
            .tree
            .selectable_region_handles_state(region)?
            .hit_test_endpoint(point)?;
        Some((region, endpoint))
    }

    fn serialize_touch_handle_grips(&self) -> bool {
        cfg!(target_arch = "wasm32")
            || matches!(
                self.text_target_platform,
                TargetPlatform::Ios | TargetPlatform::MacOs
            )
    }

    fn selectable_grip_permitted(&self, stream: (u64, u64)) -> bool {
        !self.serialize_touch_handle_grips()
            || !self.selectable_region_handle_drags.iter().any(|drag| {
                drag.stream != stream && drag.admitted && drag.kind == PointerDeviceKind::Touch
            })
    }

    fn selectable_grip_origin(
        &self,
        region: ElementId,
        moves_anchor: bool,
    ) -> Option<incular_widgets::TextSelectionHandle> {
        let handles = self
            .tree
            .selectable_region_handles_state(region)?
            .handles()?;
        let before = self
            .tree
            .selectable_region_start_handle_moves_anchor(region)?;
        if before == moves_anchor {
            Some(handles.start)
        } else {
            handles.end
        }
    }

    pub(super) fn route_selectable_region_handle(
        &mut self,
        event: incular_gestures::RawPointerEvent,
        down_hit: Option<(ElementId, TextSelectionHandleEndpoint)>,
    ) -> Option<ElementId> {
        let point = event.position;
        let stream = (event.device, event.pointer);
        match event.phase {
            PointerPhase::Down => {
                let (region, endpoint) = down_hit?;
                let handles = self
                    .tree
                    .selectable_region_handles_state(region)?
                    .handles()?;
                let start_moves_anchor = self
                    .tree
                    .selectable_region_start_handle_moves_anchor(region)?;
                let moves_anchor =
                    (endpoint == TextSelectionHandleEndpoint::Start) == start_moves_anchor;
                if self.selectable_region_handle_drags.iter().any(|drag| {
                    drag.stream == stream
                        || (drag.region == region && drag.moves_anchor == moves_anchor)
                }) {
                    return Some(region);
                }
                self.cancel_text_long_press();
                self.selectable_taps = None;
                self.selectable_keyboard_edge = None;
                self.selectable_region_handle_drags
                    .push(SelectableRegionHandleDrag {
                        stream,
                        region,
                        kind: event.kind,
                        admitted: self.selectable_grip_permitted(stream),
                        last_point: point,
                        moves_anchor,
                        down: point,
                        origin: handles.endpoint(endpoint)?,
                        scroll_owner: self.tree.selectable_handle_scroll_owner(
                            region,
                            moves_anchor,
                            point,
                        ),
                        moved: false,
                    });
                Some(region)
            }
            PointerPhase::Move => {
                let index = self
                    .selectable_region_handle_drags
                    .iter()
                    .position(|drag| drag.stream == stream)?;
                let mut drag = self.selectable_region_handle_drags.remove(index);
                let previous = std::mem::replace(&mut drag.last_point, point);
                if !self.selectable_grip_permitted(stream) {
                    self.selectable_region_handle_drags.insert(index, drag);
                    return Some(drag.region);
                }
                if !drag.admitted || drag.kind != PointerDeviceKind::Touch {
                    let Some(origin) = self.selectable_grip_origin(drag.region, drag.moves_anchor)
                    else {
                        return Some(drag.region);
                    };
                    drag.admitted = true;
                    drag.origin = origin;
                    drag.down = previous;
                }
                let delta = point - drag.down;
                let first_move = !drag.moved;
                drag.moved |= delta != Offset::ZERO;
                if drag.moved {
                    // A scrolled follow-up belongs to the most recent
                    // admitted movement, not the last pointer to press.
                    self.selectable_region_handle_drags.push(drag);
                    if first_move
                        && let Some(menu) = self.tree.selectable_text_context_menu(drag.region)
                    {
                        menu.hide();
                    }
                    let height = self
                        .tree
                        .selectable_region_handle_geometry(drag.region)
                        .zip(
                            self.tree
                                .selectable_region_start_handle_moves_anchor(drag.region),
                        )
                        .and_then(|(handles, first_moves_anchor)| {
                            if first_moves_anchor == drag.moves_anchor {
                                Some(handles.start)
                            } else {
                                handles.end
                            }
                        })
                        .map_or(drag.origin.line_height, |handle| handle.line_height);
                    let target = drag.origin.anchor + delta - Offset::new(0., height * 0.5);
                    if let Some(changed) = self.tree.drag_selectable_region_handle(
                        drag.region,
                        drag.moves_anchor,
                        target,
                    ) {
                        if changed
                            && self.text_target_platform == TargetPlatform::Android
                            && self.selectable_region_handle_drags.iter().any(|other| {
                                other.admitted && other.kind == PointerDeviceKind::Touch
                            })
                        {
                            self.tree.emit_haptic_feedback(
                                incular_platform::HapticFeedbackType::SelectionClick,
                            );
                        }
                        self.show_selectable_region_handles(drag.region);
                        self.tree.update_selectable_region_magnifier(
                            drag.region,
                            drag.moves_anchor,
                            point,
                        );
                        self.mark_selectable_gesture_changing(drag.region);
                        self.frame_requested = true;
                    }
                    if let Some(owner) = drag.scroll_owner {
                        self.arm_selection_edge_scroll(owner, drag.down, target, self.input_now());
                    }
                } else {
                    self.selectable_region_handle_drags.insert(index, drag);
                }
                Some(drag.region)
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                let index = self
                    .selectable_region_handle_drags
                    .iter()
                    .position(|drag| drag.stream == stream)?;
                let drag = self.selectable_region_handle_drags.remove(index);
                if !self.selectable_grip_permitted(stream) {
                    return Some(drag.region);
                }
                self.stop_selection_edge_scroll();
                self.finalize_selectable_gesture();
                if self.selectable_region_handle_drags.is_empty() {
                    self.frame_requested |= self.tree.hide_selectable_region_magnifier(drag.region);
                    if event.phase == PointerPhase::Up && drag.moved {
                        self.show_selectable_touch_menu(drag.region, point);
                        self.frame_requested = true;
                    }
                }
                Some(drag.region)
            }
            PointerPhase::Enter | PointerPhase::Exit => None,
        }
    }

    fn show_selectable_region_handles(&mut self, target: ElementId) {
        let Some(region) = self.tree.selectable_keyboard_region(target) else {
            return;
        };
        let Some(state) = self.tree.selectable_region_handles_state(region) else {
            return;
        };
        let Some(handles) = self.tree.selectable_region_handle_geometry(region) else {
            return;
        };
        if state.is_showing() {
            self.frame_requested |= state.update(handles);
        } else {
            state.show(handles);
            self.frame_requested = true;
        }
        self.active_selectable_handles = Some(region);
    }

    pub(super) fn hide_selectable_region_handles(&mut self, region: ElementId) -> bool {
        if self.active_selectable_handles != Some(region) {
            return false;
        }
        self.active_selectable_handles = None;
        let changed = self.tree.hide_selectable_region_magnifier(region)
            | self
                .tree
                .selectable_region_handles_state(region)
                .is_some_and(|state| state.hide());
        self.frame_requested |= changed;
        changed
    }

    pub(super) fn sync_selectable_region_handles(&mut self, now: Instant) -> bool {
        let Some(region) = self.active_selectable_handles else {
            return false;
        };
        let Some(state) = self.tree.selectable_region_handles_state(region) else {
            self.active_selectable_handles = None;
            return false;
        };
        let Some(handles) = self.tree.selectable_region_handle_geometry(region) else {
            return self.hide_selectable_region_handles(region);
        };
        let size = self.environment.borrow().viewport;
        let within_view = |point: Offset| {
            size.width <= 0.
                || size.height <= 0.
                || (point.x >= 0.
                    && point.y >= 0.
                    && point.x <= size.width
                    && point.y <= size.height)
        };
        state.update_individual_viewport(
            incular_widgets::TextSelectionHandleViewport {
                handles,
                start_in_viewport: within_view(handles.start.anchor),
                end_in_viewport: handles.end.is_some_and(|end| within_view(end.anchor)),
            },
            now,
        )
    }

    /// Selects all content as a selection-toolbar action (rather than
    /// a keyboard shortcut) and presents the region's usual toolbar.
    pub fn select_all_from_selectable_region_toolbar(&mut self, region: ElementId) -> bool {
        if self.tree.selectable_keyboard_region(region) != Some(region)
            || !self.select_all_in_selectable_region(region)
        {
            return false;
        }
        self.show_selectable_region_handles(region);
        if let Some(bounds) = self.tree.element_bounds(region) {
            let point =
                bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
            self.show_selectable_touch_menu(region, point);
        }
        self.frame_requested = true;
        true
    }

    /// Dismisses the framework toolbar of a mounted selection region.
    pub fn hide_selectable_region_toolbar(&mut self, region: ElementId) -> bool {
        if self.tree.selectable_keyboard_region(region) != Some(region) {
            return false;
        }
        self.hide_selectable_region_toolbar_only(region)
            | self.hide_selectable_region_handles(region)
    }

    pub(super) fn hide_selectable_region_toolbar_only(&mut self, region: ElementId) -> bool {
        if self.active_selectable_toolbar == Some(region) {
            self.active_selectable_toolbar = None;
        }
        let hidden = self
            .tree
            .selectable_text_context_menu(region)
            .is_some_and(|menu| menu.hide());
        self.frame_requested |= hidden;
        hidden
    }

    /// Clears the live selection of a mounted region, including the
    /// retained paragraph ranges and any pointer movement still editing them.
    /// Pass the region's element, not a child paragraph or editable field.
    pub fn clear_selectable_region_selection(&mut self, region: ElementId) -> bool {
        if self.tree.selectable_keyboard_region(region) != Some(region) {
            return false;
        }
        if self
            .pending_selectable_span_press
            .as_ref()
            .is_some_and(|press| self.tree.selectable_text_region(press.label) == Some(region))
        {
            self.pending_selectable_span_press = None;
        }
        if self
            .captured_selectable_text
            .is_some_and(|label| self.tree.selectable_text_region(label) == Some(region))
        {
            self.cancel_text_long_press();
            self.captured_selectable_text = None;
            self.selectable_tap_menu_was_showing = false;
            self.finalize_selectable_gesture();
        }
        if self.selectable_taps.is_some_and(|run| run.area == region) {
            self.selectable_taps = None;
        }
        let grips_before = self.selectable_region_handle_drags.len();
        self.selectable_region_handle_drags
            .retain(|drag| drag.region != region);
        if self.selectable_region_handle_drags.len() != grips_before {
            self.stop_selection_edge_scroll();
            self.finalize_selectable_gesture();
        }
        if self
            .selectable_keyboard_edge
            .is_some_and(|edge| edge.area == region)
        {
            self.selectable_keyboard_edge = None;
        }
        let changed = self.tree.selectable_text_clear_selection(region);
        self.hide_selectable_region_handles(region);
        if self.browser_selection_region == Some(region) {
            self.clear_browser_selection_projection();
        }
        self.frame_requested |= changed;
        changed
    }

    fn defers_single_selectable_tap(&self, kind: PointerDeviceKind) -> bool {
        !self.is_desktop_text_platform()
            && matches!(kind, PointerDeviceKind::Mouse | PointerDeviceKind::Touch)
    }

    pub(super) fn selectable_tap_allows_long_press(&self, kind: PointerDeviceKind) -> bool {
        kind != PointerDeviceKind::Touch
            || self
                .selectable_taps
                .is_none_or(|run| run.kind != kind || run.effective == 1)
    }

    fn mark_selectable_gesture_changing(&mut self, label: ElementId) {
        let status = self.tree.selectable_region_status_notifier(label);
        if self.selection_gesture_status != status {
            self.finalize_selectable_gesture();
            self.selection_gesture_status = status;
        }
        if let Some(status) = self.selection_gesture_status.clone() {
            status.mark_changing();
        }
    }

    pub(super) fn cancel_captured_mouse_selection(&mut self) {
        // The mouse TapAndPan recognizer clears on cancellation. A touch
        // long-press or a handle drag has a different cancellation contract.
        let Some(run) = self
            .selectable_taps
            .filter(|run| run.kind == PointerDeviceKind::Mouse && run.last_up.is_none())
        else {
            return;
        };
        if self.selectable_region_handle_drags.is_empty()
            && self
                .captured_selectable_text
                .is_some_and(|label| self.tree.selectable_text_region(label) == Some(run.area))
        {
            self.clear_selectable_region_selection(run.area);
        }
    }

    pub(super) fn finalize_selectable_gesture(&mut self) {
        if let Some(status) = self.selection_gesture_status.take() {
            status.finalize();
        }
    }

    /// The literal recognizer lost to mouse dragging. Use the original
    /// down position as the anchor; do not give a successful link tap focus
    /// or a collapsed range before the race has resolved.
    pub(super) fn begin_deferred_selectable_span_drag(&mut self) {
        let Some(press) = self.pending_selectable_span_press.take() else {
            return;
        };
        if self.tree.selectable_keyboard_region(press.label).is_none() {
            return;
        }
        self.cancel_text_long_press();
        self.set_focus(Some(press.label));
        self.captured_selectable_text = Some(press.label);
        self.selectable_tap_menu_was_showing = press.menu_was_showing;
        self.selectable_text_primary_down(
            press.label,
            press.position,
            PointerDeviceKind::Mouse,
            press.device,
        );
        self.frame_requested = true;
    }

    fn next_selectable_tap_count(
        &self,
        area: ElementId,
        position: Offset,
        kind: PointerDeviceKind,
        device: u64,
    ) -> u32 {
        use incular_widgets::internal::gesture_constants::{DOUBLE_TAP_SLOP, DOUBLE_TAP_TIMEOUT};
        let now = self.input_now();
        self.selectable_taps
            .filter(|run| {
                let delta = position - run.down;
                run.area == area
                    && run.kind == kind
                    && run.device == device
                    && run
                        .last_up
                        .is_some_and(|up| now.saturating_duration_since(up) <= DOUBLE_TAP_TIMEOUT)
                    && delta.x.hypot(delta.y) <= DOUBLE_TAP_SLOP
            })
            .map_or(1, |run| run.count.saturating_add(1))
    }

    fn effective_selectable_tap_count(&self, count: u32, mobile_touch: bool) -> u32 {
        match self.text_shortcut_platform {
            TextShortcutPlatform::Android if mobile_touch => 1 + (count - 1) % 2,
            TextShortcutPlatform::Linux | TextShortcutPlatform::Android => 1 + (count - 1) % 3,
            _ => count.min(3),
        }
    }

    /// On native mobile, only the second touch enters a drag race with an
    /// ancestor scrollable. An ordinary finger swipe must remain scrollable.
    pub(super) fn selectable_word_drag_candidate(
        &self,
        label: ElementId,
        position: Offset,
        kind: PointerDeviceKind,
        device: u64,
    ) -> bool {
        if cfg!(target_arch = "wasm32")
            || kind != PointerDeviceKind::Touch
            || !self.defers_single_selectable_tap(kind)
        {
            return false;
        }
        let Some(area) = self.tree.selectable_text_region(label) else {
            return false;
        };
        let count = self.next_selectable_tap_count(area, position, kind, device);
        self.effective_selectable_tap_count(count, true) == 2
    }

    pub(super) fn selectable_text_primary_down(
        &mut self,
        label: ElementId,
        position: Offset,
        kind: PointerDeviceKind,
        device: u64,
    ) -> bool {
        self.selectable_keyboard_edge = None;
        let mobile_touch =
            kind == PointerDeviceKind::Touch && self.defers_single_selectable_tap(kind);
        let area = if kind == PointerDeviceKind::Mouse || mobile_touch {
            self.tree.selectable_text_region(label)
        } else {
            None
        };
        let Some(area) = area else {
            if self.defers_single_selectable_tap(kind) {
                // A finger drag without an accepted long press must not
                // leave a collapsed range behind. Resolve taps only on Up.
                return true;
            }
            return self
                .tree
                .selectable_text_set_selection(label, position, false);
        };
        let count = self.next_selectable_tap_count(area, position, kind, device);
        let effective = self.effective_selectable_tap_count(count, mobile_touch);
        let delayed_word = effective == 2
            && mobile_touch
            && cfg!(target_arch = "wasm32")
            && self.text_target_platform == TargetPlatform::Ios;
        let inert_touch = effective == 3 && mobile_touch;
        let unit = match effective {
            2 if !delayed_word => self
                .tree
                .selectable_text_select_word_at(label, position)
                .map(SelectableTapUnit::Word),
            3 if !inert_touch => self
                .tree
                .selectable_text_select_paragraph_at(label, position)
                .map(SelectableTapUnit::Paragraph),
            _ => None,
        };
        let deferred = effective == 1 && self.defers_single_selectable_tap(kind);
        self.selectable_taps = Some(SelectableTapRun {
            area,
            anchor: label,
            device,
            kind,
            down: position,
            last_up: None,
            count,
            effective,
            unit,
            dragged: false,
            deferred,
            delayed_word,
        });
        if deferred || inert_touch || delayed_word {
            return true;
        }
        let desktop_first_press =
            effective == 1 && kind == PointerDeviceKind::Mouse && self.is_desktop_text_platform();
        let extend = desktop_first_press && self.keyboard_modifiers.shift();
        if desktop_first_press && !extend {
            // Clearing and placing a caret are distinct Flutter selection
            // changes. In particular, listeners see absent content before
            // the new collapsed range reports an empty string.
            self.tree.selectable_text_clear_selection(label);
        }
        let selected = unit.is_some()
            || self
                .tree
                .selectable_text_set_selection(label, position, extend);
        if selected {
            self.mark_selectable_gesture_changing(label);
        }
        selected
    }

    pub(super) fn selectable_text_primary_drag(
        &mut self,
        current: ElementId,
        target: Option<ElementId>,
        position: Offset,
        kind: PointerDeviceKind,
    ) -> Option<ElementId> {
        let mobile_touch =
            kind == PointerDeviceKind::Touch && self.defers_single_selectable_tap(kind);
        if mobile_touch && self.selectable_taps.is_none_or(|run| run.effective != 2) {
            return None;
        }
        if let Some(run) = self.selectable_taps.as_mut() {
            let delta = position - run.down;
            run.dragged |= delta.x.hypot(delta.y) > PRECISE_POINTER_HIT_SLOP;
            let mut run = *run;
            if mobile_touch
                && cfg!(target_arch = "wasm32")
                && matches!(
                    self.text_target_platform,
                    TargetPlatform::Android | TargetPlatform::Fuchsia
                )
            {
                return None;
            }
            if run.delayed_word {
                if !run.dragged {
                    return None;
                }
                let word = self
                    .tree
                    .selectable_text_select_word_at(run.anchor, run.down)?;
                run.unit = Some(SelectableTapUnit::Word(word));
                run.delayed_word = false;
                self.selectable_taps = Some(run);
                self.mark_selectable_gesture_changing(run.anchor);
            }
            if run.deferred {
                if !run.dragged {
                    return None;
                }
                if !self
                    .tree
                    .selectable_text_set_selection(run.anchor, run.down, false)
                {
                    return None;
                }
                if let Some(run) = self.selectable_taps.as_mut() {
                    run.deferred = false;
                }
            }
            if let Some(unit) = run.unit {
                if !run.dragged {
                    return None;
                }
                let target = match unit {
                    SelectableTapUnit::Word(word) => self
                        .tree
                        .selectable_text_extend_word_drag(run.anchor, word, target, position),
                    SelectableTapUnit::Paragraph(paragraph) => {
                        self.tree.selectable_text_extend_paragraph_drag(
                            run.anchor, paragraph, target, position,
                        )
                    }
                }?;
                self.mark_selectable_gesture_changing(target);
                return Some(target);
            }
        }
        let target = self
            .tree
            .selectable_text_extend_pointer_drag(current, target, position)?;
        if kind == PointerDeviceKind::Mouse {
            self.mark_selectable_gesture_changing(target);
        }
        Some(target)
    }

    pub(super) fn stop_selection_edge_scroll(&mut self) {
        if let Some(scroll) = self.selection_edge_scroll.take() {
            scroll.activity.finish();
        }
    }

    pub(super) fn update_selection_edge_scroll(&mut self, position: Offset, now: Instant) {
        let Some(run) = self.selectable_taps.filter(|run| {
            run.kind == PointerDeviceKind::Mouse && run.dragged && run.last_up.is_none()
        }) else {
            self.stop_selection_edge_scroll();
            return;
        };
        self.arm_selection_edge_scroll(run.anchor, run.down, position, now);
    }

    fn arm_selection_edge_scroll(
        &mut self,
        label: ElementId,
        down: Offset,
        position: Offset,
        now: Instant,
    ) {
        if let Some(scroll) = self.selection_edge_scroll.as_mut() {
            if scroll.activity.is_current()
                && self
                    .tree
                    .selection_edge_scroll_geometry(
                        scroll.owner,
                        scroll.activity.controller(),
                        position,
                    )
                    .is_some()
            {
                scroll.position = position;
                return;
            }
            self.stop_selection_edge_scroll();
            return;
        }
        let Some((owner, controller)) = self.tree.selection_edge_scroll_owner(label, down) else {
            return;
        };
        let Some(attachment) = controller.attachment_id() else {
            return;
        };
        if self
            .tree
            .selection_edge_scroll_geometry(owner, &controller, position)
            .is_none()
        {
            return;
        }
        let activity = controller.start_owned_activity(incular_scroll::ActivityOrigin::Animation);
        if activity.is_current() && controller.attachment_id() == Some(attachment) {
            self.selection_edge_scroll = Some(SelectionEdgeScroll {
                owner,
                attachment,
                position,
                at: now,
                activity,
            });
            self.frame_requested = true;
        }
    }

    /// Advance against the current geometry before layout. Flutter advances
    /// at most 20 logical pixels in each 33ms linear selection scroll step.
    pub(super) fn pump_selection_edge_scroll(&mut self, now: Instant) -> Option<(Offset, Offset)> {
        let mut scroll = self.selection_edge_scroll.take()?;
        let controller = scroll.activity.controller();
        if (self.captured_selectable_text.is_none()
            && self.selectable_region_handle_drags.is_empty())
            || controller.attachment_id() != Some(scroll.attachment)
            || !scroll.activity.is_current()
        {
            scroll.activity.finish();
            return None;
        }
        let Some((delta, sample)) =
            self.tree
                .selection_edge_scroll_geometry(scroll.owner, controller, scroll.position)
        else {
            scroll.activity.finish();
            return None;
        };
        let elapsed = now.saturating_duration_since(scroll.at).as_secs_f32();
        scroll.at = now;
        let previous = controller.offset();
        let commit = scroll
            .activity
            .drive(delta * (elapsed / 0.033).clamp(0., 1.))?;
        if !scroll.activity.is_current()
            || controller.offset() != commit.offset
            || controller.revision() != commit.revision
        {
            scroll.activity.finish();
            return None;
        }
        let moved = (commit.offset != previous).then_some((sample, scroll.position));
        if self
            .tree
            .selection_edge_scroll_geometry(scroll.owner, controller, scroll.position)
            .is_some()
        {
            self.selection_edge_scroll = Some(scroll);
        } else {
            scroll.activity.finish();
        }
        moved
    }

    /// Extend after the scroll geometry is committed. A physical hit at
    /// the inner edge selects the newly materialized paragraph, but its
    /// range is computed from the real pointer beyond that edge.
    pub(super) fn refresh_scrolled_selection(&mut self, sample: Offset, actual: Offset) {
        let hit = self.tree.selectable_text_at(sample);
        if let Some(drag) = self
            .selectable_region_handle_drags
            .iter()
            .rev()
            .find(|drag| drag.admitted && drag.moved)
            .copied()
        {
            if self
                .tree
                .drag_selectable_region_handle_with_hit(drag.region, drag.moves_anchor, actual, hit)
                .is_some()
            {
                self.show_selectable_region_handles(drag.region);
                self.mark_selectable_gesture_changing(drag.region);
            }
            return;
        }
        let Some(current) = self.captured_selectable_text else {
            return;
        };
        let target = if let Some(press) = self.text_long_press
            && press.started
            && let (LongPressTarget::Label(anchor), Some(held)) =
                (press.target, press.held_selection)
        {
            let target = self.extend_held_selection(anchor, held, hit, actual);
            if let Some(target) = target {
                self.mark_selectable_gesture_changing(target);
            }
            target
        } else {
            self.selectable_text_primary_drag(current, hit, actual, PointerDeviceKind::Mouse)
        };
        if let Some(target) = target {
            self.captured_selectable_text = Some(target);
            self.set_focus(Some(target));
        }
    }

    fn toggle_ios_selection_toolbar_on_tap(
        &mut self,
        label: ElementId,
        point: Offset,
        was_showing: bool,
    ) -> bool {
        if self.text_shortcut_platform != TextShortcutPlatform::Ios
            || !self.tree.selectable_region_selection_contains(label, point)
        {
            return false;
        }
        if let Some(menu) = self.tree.selectable_text_context_menu(label) {
            if was_showing {
                menu.hide();
            } else {
                self.show_selectable_touch_menu(label, point);
            }
            self.frame_requested = true;
        }
        true
    }

    pub(super) fn selectable_text_primary_up(
        &mut self,
        label: ElementId,
        position: Offset,
        kind: PointerDeviceKind,
        pending_label_tap: bool,
        menu_was_showing: bool,
    ) {
        let now = self.input_now();
        if kind == PointerDeviceKind::Touch && self.defers_single_selectable_tap(kind) {
            let run = self.selectable_taps.take();
            let effective = run.map_or(1, |run| run.effective);
            if effective == 1 && pending_label_tap {
                if !self.toggle_ios_selection_toolbar_on_tap(label, position, menu_was_showing)
                    && self
                        .tree
                        .selectable_text_set_selection(label, position, false)
                {
                    self.mark_selectable_gesture_changing(label);
                }
            } else if effective == 2 && run.is_some_and(|run| run.unit.is_some()) {
                self.show_selectable_region_handles(label);
                let dragged = run.is_some_and(|run| run.dragged);
                if dragged
                    || !self.toggle_ios_selection_toolbar_on_tap(label, position, menu_was_showing)
                {
                    self.show_selectable_touch_menu(label, position);
                }
            } else if effective == 3 {
                // iOS retains its previous word; tapping it can still
                // toggle the toolbar, but cannot select a whole paragraph.
                self.toggle_ios_selection_toolbar_on_tap(label, position, menu_was_showing);
            }
            if let Some(mut run) = run
                && !run.dragged
                && (pending_label_tap || effective > 1)
            {
                run.last_up = Some(now);
                self.selectable_taps = Some(run);
            }
            return;
        }
        let Some(run) = self.selectable_taps.as_mut() else {
            return;
        };
        let delta = position - run.down;
        if kind != PointerDeviceKind::Mouse
            || run.dragged
            || delta.x.hypot(delta.y) > PRECISE_POINTER_HIT_SLOP
        {
            self.selectable_taps = None;
        } else {
            run.last_up = Some(now);
            if run.deferred
                && !self.toggle_ios_selection_toolbar_on_tap(label, position, menu_was_showing)
                && self
                    .tree
                    .selectable_text_set_selection(label, position, false)
            {
                self.mark_selectable_gesture_changing(label);
            }
        }
    }
}

/// A run of consecutive primary taps on one field and the drag that follows
/// the latest press.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextTapRun {
    pub(super) field: ElementId,
    down_position: Offset,
    word_drag_anchor: Option<Offset>,
    last_up: Option<Instant>,
    raw_count: u32,
    effective_count: u32,
    shift: bool,
    dragged: bool,
    ios_misspelling_tap: bool,
    menu_was_showing: bool,
    /// Whether the field had focus before this press, so its tap asks for
    /// the keyboard again rather than attaching it.
    was_focused: bool,
}

impl Runtime {
    pub(super) fn track_keyboard_modifiers(&mut self, event: &KeyboardEvent) {
        let mut modifiers = event.modifiers;
        // Some hosts report the modifiers from before the key itself.
        let changed = match event.code {
            Code::ShiftLeft | Code::ShiftRight => incular_core::Modifiers::SHIFT,
            Code::ControlLeft | Code::ControlRight => incular_core::Modifiers::CONTROL,
            Code::MetaLeft | Code::MetaRight => incular_core::Modifiers::META,
            Code::AltLeft | Code::AltRight => incular_core::Modifiers::ALT,
            _ => incular_core::Modifiers::empty(),
        };
        modifiers.set(changed, event.state.is_down());
        self.keyboard_modifiers = modifiers;
    }

    fn is_desktop_text_platform(&self) -> bool {
        matches!(
            self.text_shortcut_platform,
            TextShortcutPlatform::MacOs
                | TextShortcutPlatform::Linux
                | TextShortcutPlatform::Windows
        )
    }

    /// `_TextSelectionGestureDetectorState._getEffectiveConsecutiveTapCount`.
    fn effective_tap_count(&self, raw: u32) -> u32 {
        match self.text_shortcut_platform {
            TextShortcutPlatform::Android | TextShortcutPlatform::Linux => {
                if raw <= 3 {
                    raw
                } else if raw.is_multiple_of(3) {
                    3
                } else {
                    raw % 3
                }
            }
            TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs => raw.min(3),
            TextShortcutPlatform::Windows => {
                if raw < 2 {
                    raw
                } else {
                    2 + raw % 2
                }
            }
        }
    }

    pub(super) fn text_field_leaves_pointer_to_caller(&self, field: ElementId) -> bool {
        self.tree.text_field_renderer_ignores_pointer(field)
            && !self.tree.text_field_has_selection_gesture_builder(field)
    }

    /// `onTapDown`, `onDoubleTapDown` and `onTripleTapDown` of Flutter's
    /// `TextSelectionGestureDetectorBuilder` for a primary press.
    pub(super) fn continues_text_tap_series(
        &self,
        field: ElementId,
        position: Offset,
        now: Instant,
    ) -> bool {
        use incular_widgets::internal::gesture_constants::{DOUBLE_TAP_SLOP, DOUBLE_TAP_TIMEOUT};
        // With both recognizers installed, the renderer wins an ordinary
        // tap on Up. The outer builder loses that arena entry and does not
        // carry that tap into a subsequent builder drag.
        if self.tree.text_field_has_selection_gesture_builder(field)
            && !self.tree.text_field_renderer_ignores_pointer(field)
        {
            return false;
        }
        self.text_taps.is_some_and(|run| {
            run.field == field
                && run
                    .last_up
                    .is_some_and(|up| now.saturating_duration_since(up) <= DOUBLE_TAP_TIMEOUT)
                && (position - run.down_position)
                    .x
                    .hypot((position - run.down_position).y)
                    <= DOUBLE_TAP_SLOP
        })
    }

    pub(super) fn text_field_primary_down(
        &mut self,
        field: ElementId,
        position: Offset,
        was_focused: bool,
        kind: PointerDeviceKind,
        menu_was_showing: bool,
        shift: bool,
    ) {
        let now = self.input_now();
        let consecutive = self.continues_text_tap_series(field, position, now);
        let raw_count = if consecutive {
            self.text_taps.map_or(1, |run| run.raw_count + 1)
        } else {
            1
        };
        let effective_count = self.effective_tap_count(raw_count);
        let touch = matches!(
            kind,
            PointerDeviceKind::Touch
                | PointerDeviceKind::Stylus
                | PointerDeviceKind::InvertedStylus
        );
        let ios_touch_tap = self.text_shortcut_platform == TextShortcutPlatform::Ios
            && self.tree.text_field_uses_platform_tap_selection(field)
            && matches!(kind, PointerDeviceKind::Touch | PointerDeviceKind::Unknown)
            && effective_count == 1
            && !shift;
        let ios_misspelling_tap = ios_touch_tap
            && self.tree.text_field_spell_check_toolbar(field).is_some()
            && self
                .tree
                .text_field_position_at(field, position)
                .is_some_and(|(offset, _)| {
                    self.tree
                        .text_field_suggestion_span_at_cursor_index(field, offset)
                        .is_some()
                });
        self.text_taps = Some(TextTapRun {
            field,
            down_position: position,
            word_drag_anchor: None,
            last_up: None,
            raw_count,
            effective_count,
            shift,
            dragged: false,
            ios_misspelling_tap,
            menu_was_showing,
            was_focused,
        });
        // iOS single taps select at release, including precise devices.
        // Android Shift-taps also wait before moving the range.
        if effective_count == 1
            && (self.text_shortcut_platform == TextShortcutPlatform::Ios
                || (self.text_shortcut_platform == TextShortcutPlatform::Android && shift))
        {
            return;
        }
        self.hide_text_field_overlays(field);
        let previous = self.observed_editor_selection(field);
        // Handle drags have already taken their own path. Only the
        // standard Android selection gesture asks the handwriting host
        // about a first pen tap; the browser owns pen input on the web.
        let start_handwriting = !cfg!(target_arch = "wasm32")
            && self.text_target_platform == TargetPlatform::Android
            && effective_count == 1
            && matches!(
                kind,
                PointerDeviceKind::Stylus | PointerDeviceKind::InvertedStylus
            )
            && self.tree.text_field_has_selection_gesture_builder(field)
            && self.tree.flutter_handwriting_eligible(field)
            && self
                .android_stylus_handwriting
                .as_ref()
                .is_some_and(|host| (host.is_available)());
        match effective_count {
            2 => {
                self.text_field_select_word_at(field, position, now);
                // `onDoubleTapDown`: a touch or stylus double tap shows the
                // toolbar for the new word; a mouse double click does not
                // (`shouldShowSelectionToolbar`).
                if touch {
                    self.show_text_field_touch_menu(field, position);
                    self.show_text_field_handles(field);
                }
            }
            3 => self.text_field_select_boundaries_in_range(field, position, position, now),
            _ => {
                if !(self.is_desktop_text_platform()
                    && shift
                    && self.text_field_shift_tap(field, position, was_focused, now))
                {
                    self.tree.text_field_set_caret(field, position, false, now);
                    // Flutter `_shouldShowSelectionHandles`: an Android touch tap that
                    // places the caret in a focused field shows the caret handle.
                    if touch
                        && !start_handwriting
                        && was_focused
                        && self.text_shortcut_platform == TextShortcutPlatform::Android
                    {
                        self.show_text_field_handles(field);
                    }
                }
            }
        }
        let cause = if start_handwriting {
            SelectionChangedCause::StylusHandwriting
        } else if effective_count == 2 {
            SelectionChangedCause::DoubleTap
        } else {
            SelectionChangedCause::Tap
        };
        self.report_editor_selection_delta(field, previous, cause);
        if start_handwriting && let Some(host) = &self.android_stylus_handwriting {
            (host.start)();
        }
    }

    /// `_extendSelection` (Android, Linux, Windows) or
    /// `_expandSelection` (iOS, macOS).
    fn text_field_shift_tap(
        &mut self,
        field: ElementId,
        position: Offset,
        was_focused: bool,
        now: Instant,
    ) -> bool {
        let (Some((offset, _)), Some(controller)) = (
            self.tree.text_field_position_at(field, position),
            self.tree.text_controller(field),
        ) else {
            return false;
        };
        let Some(current) = controller.selection_if_set() else {
            return false;
        };
        let expands = matches!(
            self.text_shortcut_platform,
            TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
        );
        let (from, affinity) = if expands && !was_focused {
            (TextSelection::collapsed(0), TextAffinity::Downstream)
        } else {
            (current, controller.caret_affinity())
        };
        let anchor = if expands && offset.abs_diff(from.base) < offset.abs_diff(from.extent) {
            from.extent
        } else {
            from.base
        };
        self.tree
            .text_field_select(field, TextSelection::new(anchor, offset), affinity, now)
    }

    /// `onDragSelectionUpdate` for the press that started at the run's
    /// latest down.
    pub(super) fn text_field_primary_drag(
        &mut self,
        field: ElementId,
        position: Offset,
        kind: PointerDeviceKind,
    ) {
        if !self.text_field_touch_drag_selects(field, kind) {
            return;
        }
        if self.text_shortcut_platform == TextShortcutPlatform::Ios
            && let Some(run) = self.text_taps.as_mut()
            && run.field == field
            && run.effective_count == 1
            && !run.dragged
        {
            let delta = position - run.down_position;
            if delta.x.hypot(delta.y) <= editor_tap_slop(kind) {
                return;
            }
            run.dragged = true;
        }
        let previous = self.observed_editor_selection(field);
        let now = self.input_now();
        match self.text_taps.filter(|run| run.field == field) {
            Some(run)
                if run.shift
                    && (self.is_desktop_text_platform()
                        || self.text_shortcut_platform == TextShortcutPlatform::Android) =>
            {
                // Shift-drag keeps the selection's base and moves its extent.
                self.tree.text_field_set_caret(field, position, true, now);
            }
            Some(run) if run.effective_count == 2 => {
                let anchor = run.word_drag_anchor.or_else(|| {
                    let delta = position - run.down_position;
                    if delta.x.hypot(delta.y) <= editor_tap_slop(kind) {
                        return None;
                    }
                    self.tree.text_field_drag_anchor(field, run.down_position)
                });
                if let Some(anchor) = anchor {
                    if let Some(live) = self.text_taps.as_mut() {
                        live.word_drag_anchor = Some(anchor);
                    }
                    let from = self.tree.text_field_position_at_drag_anchor(field, anchor);
                    self.text_field_select_words_from_position(field, from, position, now);
                }
            }
            Some(run) if run.effective_count == 3 => {
                self.text_field_select_boundaries_in_range(field, run.down_position, position, now);
            }
            _ => {
                // Android tracks a finger with a collapsed caret. A precise
                // pointer or stylus instead extends a text selection.
                let extend = self.text_shortcut_platform != TextShortcutPlatform::Android
                    || !matches!(kind, PointerDeviceKind::Touch | PointerDeviceKind::Unknown);
                self.tree.text_field_set_caret(field, position, extend, now);
            }
        }
        self.report_editor_selection_delta(field, previous, SelectionChangedCause::Drag);
    }

    pub(super) fn text_field_primary_up(
        &mut self,
        position: Offset,
        kind: PointerDeviceKind,
        was_long_press: bool,
    ) {
        let now = self.input_now();
        let Some(run) = &mut self.text_taps else {
            return;
        };
        run.last_up = Some(now);
        let run = *run;
        if self.focused != Some(run.field) {
            return;
        }
        // `TextSelectionGestureDetectorBuilder.onSingleTapUp` re-opens the
        // keyboard if this editor was already focused.
        if run.was_focused {
            self.text_input_show_requested = true;
        }
        let delta = position - run.down_position;
        let single_tap = run.effective_count == 1
            && !run.dragged
            && !was_long_press
            && delta.x.hypot(delta.y) <= editor_tap_slop(kind);
        let ios = self.text_shortcut_platform == TextShortcutPlatform::Ios;
        let android = self.text_shortcut_platform == TextShortcutPlatform::Android;
        if single_tap && run.shift && (ios || android) {
            let previous = self.observed_editor_selection(run.field);
            if android {
                self.hide_text_field_toolbar_only(run.field);
            }
            if self.text_field_shift_tap(run.field, position, run.was_focused, now) {
                self.report_editor_selection_delta(run.field, previous, SelectionChangedCause::Tap);
                return;
            }
            if android {
                self.tree
                    .text_field_set_caret(run.field, run.down_position, false, now);
                self.report_editor_selection_delta(run.field, previous, SelectionChangedCause::Tap);
            }
        }
        if single_tap && run.ios_misspelling_tap {
            let Some(controller) = self.tree.text_controller(run.field) else {
                return;
            };
            let previous = (controller.selection_if_set(), controller.caret_affinity());
            let observed = self.observed_editor_selection(run.field);
            self.text_field_select_word_at(run.field, run.down_position, now);
            self.report_editor_selection_delta(run.field, observed, SelectionChangedCause::Tap);
            let current = (controller.selection_if_set(), controller.caret_affinity());
            if previous != current {
                let _ = self.show_spell_check_suggestions_toolbar(run.field);
            } else {
                self.finish_ios_touch_toolbar(run, position, true);
            }
            return;
        }
        if single_tap && ios {
            if matches!(kind, PointerDeviceKind::Touch | PointerDeviceKind::Unknown)
                && self.tree.text_field_uses_platform_tap_selection(run.field)
            {
                self.finish_ios_touch_selection(run, position);
            } else {
                let previous = self.observed_editor_selection(run.field);
                self.tree
                    .text_field_set_caret(run.field, run.down_position, false, now);
                self.report_editor_selection_delta(run.field, previous, SelectionChangedCause::Tap);
                self.hide_text_field_overlays(run.field);
            }
            return;
        }
        if single_tap
            && android
            && !self.show_spell_check_suggestions_toolbar(run.field)
            && matches!(
                kind,
                PointerDeviceKind::Touch | PointerDeviceKind::Stylus | PointerDeviceKind::InvertedStylus
            )
            // A field with the spell overlay keeps the handles visible when
            // the tapped word is spelled correctly, including first focus.
            && (run.was_focused || self.tree.text_field_spell_check_toolbar(run.field).is_some())
        {
            self.show_text_field_handles(run.field);
        }
    }

    fn finish_ios_touch_selection(&mut self, run: TextTapRun, position: Offset) {
        let field = run.field;
        let (Some(controller), Some((offset, affinity))) = (
            self.tree.text_controller(field),
            self.tree.text_field_position_at(field, position),
        ) else {
            return;
        };
        let editable = self.tree.text_field_is_editable(field);
        let before = self.observed_editor_selection(field);
        let on_selection = controller.selection_if_set().is_some_and(|selection| {
            if selection.is_collapsed() {
                editable && selection.base == offset && affinity == controller.caret_affinity()
            } else {
                selection.start() < offset && offset < selection.end()
            }
        });
        if run.was_focused && on_selection {
            self.finish_ios_touch_toolbar(run, position, true);
            return;
        }

        // Flutter's RenderEditable uses the position saved by tap-down to
        // choose the word edge, but evaluates the toolbar against tap-up.
        let previous = (
            controller.selection_if_set(),
            controller.caret_affinity(),
            controller.selection_is_directional(),
        );
        self.select_editable_word_edge_at(field, run.down_position);
        let unchanged = previous
            == (
                controller.selection_if_set(),
                controller.caret_affinity(),
                controller.selection_is_directional(),
            );
        self.report_editor_selection_delta(field, before, SelectionChangedCause::Tap);
        self.finish_ios_touch_toolbar(run, position, unchanged && run.was_focused && editable);
    }

    fn finish_ios_touch_toolbar(&mut self, run: TextTapRun, position: Offset, toggle: bool) {
        if toggle && !run.menu_was_showing {
            self.show_text_field_touch_menu(run.field, position);
            self.frame_requested = true;
        } else {
            self.hide_text_field_toolbar_only(run.field);
        }
    }

    pub(super) fn hide_text_field_toolbar_only(&mut self, field: ElementId) {
        if let Some(state) = self.mounted_system_context_menu.as_mut()
            && state
                .owner
                .as_ref()
                .is_some_and(|(connection, _)| connection.target == field)
        {
            state.close();
        }
        if self
            .editable_toolbar_scroll
            .is_some_and(|scroll| scroll.field == field)
        {
            self.editable_toolbar_scroll = None;
        }
        if let Some(menu) = self.tree.text_field_toolbar_state(field) {
            // toggleToolbar(false) and hideToolbar(false) leave the handles.
            self.frame_requested |= menu.hide();
        }
    }

    /// Selects between two global points in a laid-out editor, preserving
    /// the first point as the base even when the second lies before it.
    /// Without a second point, places a collapsed caret. This does not
    /// request focus.
    pub fn select_editable_position_at(
        &mut self,
        field: ElementId,
        from: Offset,
        to: Option<Offset>,
    ) -> bool {
        let Some((base, affinity)) = self.tree.text_field_position_at(field, from) else {
            return false;
        };
        let extent = if let Some(point) = to {
            let Some((extent, _)) = self.tree.text_field_position_at(field, point) else {
                return false;
            };
            extent
        } else {
            base
        };
        let changed = self.tree.text_field_select(
            field,
            TextSelection::new(base, extent),
            affinity,
            self.input_now(),
        );
        self.frame_requested |= changed;
        changed
    }

    /// Like `select_editable_position_at`, but preserves the caller-provided
    /// cause for the mounted editor's selection callback. This is also
    /// available when the editor delegates its internal pointer handling.
    pub fn select_editable_position_at_with_cause(
        &mut self,
        field: ElementId,
        from: Offset,
        to: Option<Offset>,
        cause: SelectionChangedCause,
    ) -> bool {
        let previous = self.observed_editor_selection(field);
        let applied = self.select_editable_position_at(field, from, to);
        if applied {
            self.report_editor_selection_delta(field, previous, cause);
        }
        applied
    }

    /// Selects whole words between two global points in a laid-out editor.
    /// This does not request focus or change either scroll position directly.
    pub fn select_editable_words_in_range(
        &mut self,
        field: ElementId,
        from: Offset,
        to: Offset,
    ) -> bool {
        let changed = self.text_field_select_words_in_range(field, from, to, self.input_now());
        self.frame_requested |= changed;
        changed
    }

    /// Moves the caret to the word edge used by Flutter's
    /// `RenderEditable.selectWordEdge` for this global pointer position.
    pub fn select_editable_word_edge_at(&mut self, field: ElementId, point: Offset) -> bool {
        let (Some(controller), Some((offset, affinity))) = (
            self.tree.text_controller(field),
            self.tree.text_field_position_at(field, point),
        ) else {
            return false;
        };
        let (boundary, affinity) = controller.with_value(|value| {
            let effective = word_character_offset(&value.text, offset, affinity);
            let (start, end) = word_boundary_at(&value.text, effective);
            if offset <= start {
                (start, TextAffinity::Downstream)
            } else {
                (end, TextAffinity::Upstream)
            }
        });
        let changed = self.tree.text_field_select(
            field,
            TextSelection::collapsed(boundary),
            affinity,
            self.input_now(),
        );
        self.frame_requested |= changed;
        changed
    }

    /// `RenderEditable.selectWordsInRange`.
    fn text_field_select_words_in_range(
        &mut self,
        field: ElementId,
        from: Offset,
        to: Offset,
        now: Instant,
    ) -> bool {
        let from = self.tree.text_field_position_at(field, from);
        self.text_field_select_words_from_position(field, from, to, now)
    }

    fn text_field_select_words_from_position(
        &mut self,
        field: ElementId,
        from: Option<(usize, TextAffinity)>,
        to: Offset,
        now: Instant,
    ) -> bool {
        let (Some(controller), Some((from_offset, from_affinity)), Some((to_offset, to_affinity))) = (
            self.tree.text_controller(field),
            from,
            self.tree.text_field_position_at(field, to),
        ) else {
            return false;
        };
        let obscured = self.text_field_obscured(field);
        let read_only = !self.tree.text_field_is_editable(field);
        let platform = self.text_shortcut_platform;
        let (selection, affinity) = controller.with_value(|value| {
            let text = value.text.as_str();
            let (from_word, affinity) = word_at_offset(
                text,
                from_offset,
                from_affinity,
                obscured,
                read_only,
                platform,
            );
            let (to_word, _) =
                word_at_offset(text, to_offset, to_affinity, obscured, read_only, platform);
            let selection = if from_word.start() < to_word.end() {
                TextSelection::new(from_word.base, to_word.extent)
            } else {
                TextSelection::new(from_word.extent, to_word.base)
            };
            (selection, affinity)
        });
        self.tree.text_field_select(field, selection, affinity, now)
    }

    /// `selectAll` for single-line fields, else `_selectParagraphsInRange`
    /// (or `_selectLinesInRange` on Linux) between two view points.
    fn text_field_select_boundaries_in_range(
        &mut self,
        field: ElementId,
        from: Offset,
        to: Offset,
        now: Instant,
    ) {
        let Some(controller) = self.tree.text_controller(field) else {
            return;
        };
        if !self.tree.is_multiline_text_field(field) {
            let len = controller.with_value(|value| value.text.len());
            self.tree.text_field_select(
                field,
                TextSelection::new(0, len),
                TextAffinity::Downstream,
                now,
            );
            return;
        }
        let (Some((from_offset, _)), Some((to_offset, _))) = (
            self.tree.text_field_position_at(field, from),
            self.tree.text_field_position_at(field, to),
        ) else {
            return;
        };
        let lines = self.text_shortcut_platform == TextShortcutPlatform::Linux;
        let runtime: &Self = self;
        let selection = controller.with_value(|value| {
            let text = value.text.as_str();
            let range = |offset: usize| -> (usize, usize) {
                if lines {
                    let start = runtime
                        .tree
                        .text_field_line_boundary(
                            field,
                            offset,
                            TextAffinity::Downstream,
                            false,
                            false,
                        )
                        .map_or(0, |(offset, _)| offset);
                    let end = runtime
                        .tree
                        .text_field_line_boundary(
                            field,
                            offset,
                            TextAffinity::Downstream,
                            true,
                            false,
                        )
                        .map_or(text.len(), |(offset, _)| offset);
                    (start, end)
                } else {
                    // `_moveToTextBoundary` over `ParagraphBoundary`.
                    let leading_from = if offset == text.len() {
                        offset as isize - 1
                    } else {
                        offset as isize
                    };
                    let start = incular_text::TextBoundaryKind::Paragraph
                        .leading_at(text, leading_from)
                        .unwrap_or(0);
                    let end = incular_text::TextBoundaryKind::Paragraph
                        .trailing_at(text, offset as isize)
                        .unwrap_or(text.len());
                    (start, end)
                }
            };
            let (from_start, from_end) = range(from_offset);
            let (to_start, to_end) = range(to_offset);
            if from_start < to_end {
                TextSelection::new(from_start, to_end)
            } else {
                TextSelection::new(from_end, to_start)
            }
        });
        self.tree
            .text_field_select(field, selection, TextAffinity::Downstream, now);
    }
}

/// What a held press on text may turn into a long press on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LongPressTarget {
    /// An `EditableText` (`TextSelectionGestureDetector.onSingleLongTapStart`).
    Field(ElementId),
    /// A selection-disabled builder still recognizes the release of a held touch.
    FieldToolbar(ElementId),
    /// Selectable text in a selection area (`SelectableRegion` long press).
    Label(ElementId),
}

#[derive(Clone, Copy, Debug)]
enum HeldSelection {
    Word(TextSelection),
    ExistingRange,
}

/// A primary press that may become a long press after `LONG_PRESS_TIMEOUT`
/// while it stays inside the touch slop.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextLongPress {
    pub(crate) target: LongPressTarget,
    pub(crate) down_position: Offset,
    pub(crate) down_time: Instant,
    /// `_shouldShowSelectionToolbar`: a touch or stylus press shows the
    /// toolbar when the long press ends.
    pub(crate) touch: bool,
    /// The field was not focused when the press went down
    /// (`_longPressStartedWithoutFocus`).
    pub(crate) without_focus: bool,
    pub(crate) started: bool,
    /// A long press in scroll padding hits the nearest visible paragraph.
    /// The actual down position still decides its scroll owner.
    pub(crate) word_probe: Option<Offset>,
    /// A newly selected word or an existing range whose end can be dragged.
    held_selection: Option<HeldSelection>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PendingMobileTextTouch {
    pub(super) field: ElementId,
    pub(super) position: Offset,
    pub(super) menu_was_showing: bool,
    pub(super) was_focused: bool,
    pub(super) shift: bool,
}

impl PendingMobileTextTouch {
    pub(super) fn within_slop(self, position: Offset) -> bool {
        let delta = position - self.position;
        delta.x.hypot(delta.y) <= TOUCH_SLOP
    }
}

impl Runtime {
    pub(super) fn cancel_pending_mobile_text_touch(&mut self) {
        if self.pending_mobile_text_touch.take().is_some() {
            self.captured_text_field = None;
            self.text_long_press = None;
        }
    }

    pub(super) fn apply_editor_force_selections(&mut self) -> Option<ElementId> {
        let mut target = None;
        for event in self.tree.take_editor_force_selections() {
            let field = event.field;
            if !self.tree.is_text_field(field) || !self.tree.can_request_focus(field) {
                continue;
            }
            if event.starting {
                self.cancel_pending_mobile_text_touch();
                self.cancel_text_long_press();
                self.captured_text_field = None;
                self.text_taps = None;
                self.editable_scroll_drag = None;
            }
            self.set_focus_with_external_selection(Some(field), false);
            let previous = self.observed_editor_selection(field);
            let now = self.input_now();
            self.text_field_select_words_in_range(field, event.position, event.position, now);
            self.report_editor_selection_delta(field, previous, SelectionChangedCause::ForcePress);
            self.show_text_field_touch_menu(field, event.position);
            self.frame_requested = true;
            target = Some(field);
        }
        target
    }

    /// Records a primary press on a text target as a possible long press.
    pub(super) fn text_long_press_begin(
        &mut self,
        target: LongPressTarget,
        position: Offset,
        touch: bool,
        without_focus: bool,
    ) {
        self.text_long_press = Some(TextLongPress {
            target,
            down_position: position,
            down_time: self.input_now(),
            touch,
            without_focus,
            started: false,
            word_probe: None,
            held_selection: None,
        });
    }

    /// The frame-clock deadline of a pending text long press
    /// (`kLongPressTimeout`). Returns whether one is still pending, so the
    /// scheduler keeps running until it fires or is cancelled.
    pub(super) fn pump_text_long_press(&mut self, now: Instant) -> bool {
        let Some(press) = self.text_long_press else {
            return false;
        };
        if press.started {
            return false;
        }
        if now.saturating_duration_since(press.down_time) < LONG_PRESS_TIMEOUT {
            return true;
        }
        let mut press = press;
        press.started = true;
        match press.target {
            LongPressTarget::Field(field) => {
                if self.captured_text_field != Some(field) {
                    self.text_long_press = None;
                    return false;
                }
                if let Some(pending) = self.pending_mobile_text_touch
                    && pending.field == field
                {
                    if !self.tree.can_request_focus(field)
                        || (pending.was_focused && self.focused != Some(field))
                    {
                        self.cancel_pending_mobile_text_touch();
                        return false;
                    }
                    self.pending_mobile_text_touch = None;
                    self.text_taps = None;
                    self.set_focus(Some(field));
                }
                self.tree.withdraw_pending_editor_force(field);
                let previous = self.observed_editor_selection(field);
                let ios_like = matches!(
                    self.text_shortcut_platform,
                    TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
                );
                let read_only = !self.tree.text_field_is_editable(field);
                if ios_like && !press.without_focus && !read_only {
                    // iOS and macOS place the caret; a drag then extends it.
                    self.tree
                        .text_field_set_caret(field, press.down_position, false, now);
                } else {
                    // Android, Fuchsia, Linux and Windows select the word.
                    self.text_field_select_word_at(field, press.down_position, now);
                }
                self.report_editor_selection_delta(
                    field,
                    previous,
                    SelectionChangedCause::LongPress,
                );
                if self.should_magnify_long_press(field, press.touch) {
                    self.show_editable_magnifier(field, press.down_position);
                }
            }
            LongPressTarget::FieldToolbar(field) => {
                if !self.tree.is_text_field(field)
                    || !self.tree.text_field_has_selection_gesture_builder(field)
                {
                    self.text_long_press = None;
                    return false;
                }
                // Not a regular tap and no selection change or focus request
                // on start. Keep the held gesture alive until Up/Cancel.
                self.pending_mobile_text_touch = None;
                self.text_taps = None;
            }
            LongPressTarget::Label(label) => {
                if self.captured_selectable_text != Some(label) {
                    self.text_long_press = None;
                    return false;
                }
                self.tree
                    .emit_haptic_feedback(incular_platform::HapticFeedbackType::SelectionClick);
                let probe = press.word_probe.unwrap_or(press.down_position);
                press.held_selection = if self.tree.selectable_text_hit_is_selected(label, probe) {
                    Some(HeldSelection::ExistingRange)
                } else {
                    self.tree
                        .selectable_text_select_word_at(label, probe)
                        .map(HeldSelection::Word)
                };
                if press.held_selection.is_some() {
                    if press.word_probe.is_some()
                        && let Some((device, pointer)) = self.legacy_pointer
                    {
                        self.tree.accept_selectable_padding_long_press(
                            self.gesture_window(),
                            device,
                            pointer,
                        );
                    }
                    self.mark_selectable_gesture_changing(label);
                }
                self.set_focus(Some(label));
                if self.text_target_platform != TargetPlatform::Android {
                    self.show_selectable_region_handles(label);
                }
            }
        }
        self.text_long_press = Some(press);
        self.frame_requested = true;
        false
    }

    /// Cancels a pending long press once the pointer leaves the touch slop
    /// before the deadline; the press then behaves as a drag.
    pub(super) fn text_long_press_moved(&mut self, position: Offset) {
        if let Some(press) = self.text_long_press
            && !press.started
        {
            let delta = position - press.down_position;
            if delta.x.hypot(delta.y) > TOUCH_SLOP {
                self.text_long_press = None;
            }
        }
    }

    /// Handles a move of a started long press. Returns whether it owns the
    /// move, in which case the ordinary drag selection must not run.
    pub(super) fn text_long_press_move(
        &mut self,
        position: Offset,
        selectable_target: Option<ElementId>,
    ) -> bool {
        let Some(press) = self.text_long_press else {
            return false;
        };
        if !press.started {
            return false;
        }
        let now = self.input_now();
        match press.target {
            LongPressTarget::Field(field) => {
                let previous = self.observed_editor_selection(field);
                let ios_like = matches!(
                    self.text_shortcut_platform,
                    TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
                );
                let read_only = !self.tree.text_field_is_editable(field);
                if ios_like && !press.without_focus && !read_only {
                    self.tree.text_field_set_caret(field, position, true, now);
                } else {
                    self.text_field_select_words_in_range(
                        field,
                        press.down_position,
                        position,
                        now,
                    );
                }
                self.report_editor_selection_delta(
                    field,
                    previous,
                    SelectionChangedCause::LongPress,
                );
                if self.should_magnify_long_press(field, press.touch) {
                    self.show_editable_magnifier(field, position);
                }
            }
            LongPressTarget::FieldToolbar(_) => return true,
            LongPressTarget::Label(label) => {
                if let Some(held) = press.held_selection
                    && let Some(target) =
                        self.extend_held_selection(label, held, selectable_target, position)
                {
                    self.mark_selectable_gesture_changing(target);
                    self.set_focus(Some(target));
                }
                if press.held_selection.is_some() {
                    self.arm_selection_edge_scroll(label, press.down_position, position, now);
                }
            }
        }
        self.frame_requested = true;
        true
    }

    fn extend_held_selection(
        &mut self,
        label: ElementId,
        held: HeldSelection,
        hit: Option<ElementId>,
        position: Offset,
    ) -> Option<ElementId> {
        match held {
            HeldSelection::Word(word) => self
                .tree
                .selectable_text_extend_word_drag(label, word, hit, position),
            HeldSelection::ExistingRange => self
                .tree
                .selectable_text_extend_held_range(label, hit, position),
        }
    }

    /// Shows `field`'s selection handles at its selection, once its layout
    /// is known. The per-frame sync keeps them on the endpoints.
    fn show_text_field_handles(&mut self, field: ElementId) {
        if self.tree.text_field_selection_handles_visibility(field) == Some(false) {
            return;
        }
        let Some(state) = self.tree.text_field_selection_handles(field) else {
            return;
        };
        let field_direction = self.text_shortcut_platform == TextShortcutPlatform::Ios;
        let handles = if state.uses_individual_presentation() {
            self.tree
                .text_field_selection_handle_viewport(field, field_direction)
                .map(|viewport| viewport.handles)
        } else {
            self.tree
                .text_field_selection_handle_geometry_with_field_direction(field, field_direction)
        };
        if let Some(handles) = handles {
            state.show(handles);
            self.frame_requested = true;
        }
    }

    /// Closes `field`'s selection handles.
    pub(super) fn hide_text_field_handles(&mut self, field: ElementId) {
        if let Some(state) = self.tree.text_field_selection_handles(field)
            && state.hide()
        {
            self.frame_requested = true;
        }
    }

    /// Keeps the focused field's visible handles on its selection after
    /// layout. A field that stops being editable closes them.
    pub(super) fn sync_text_selection_handles(&mut self, now: Instant) -> bool {
        let Some(field) = self.focused.filter(|field| self.tree.is_text_field(*field)) else {
            return false;
        };
        let Some(state) = self.tree.text_field_selection_handles(field) else {
            return false;
        };
        let explicit = self.tree.text_field_selection_handles_visibility(field);
        if explicit == Some(false) || !self.tree.text_field_is_editable(field) {
            return state.hide();
        }
        let showing = state.is_showing();
        if !showing && explicit != Some(true) {
            return false;
        }
        let field_direction = self.text_shortcut_platform == TextShortcutPlatform::Ios;
        if state.uses_individual_presentation() {
            let Some(viewport) = self
                .tree
                .text_field_selection_handle_viewport(field, field_direction)
            else {
                return state.hide();
            };
            if !showing {
                state.show(viewport.handles);
            }
            return state.update_individual_viewport(viewport, now) || !showing;
        }
        match self
            .tree
            .text_field_selection_handle_geometry_with_field_direction(field, field_direction)
        {
            Some(handles) if showing => state.update(handles),
            Some(handles) => {
                state.show(handles);
                true
            }
            None => state.hide(),
        }
    }

    /// Whether a drag of `kind` on `field` extends its selection. Flutter
    /// `TextSelectionGestureDetectorBuilder`: mouse drags always select; on iOS
    /// touch and stylus drags never do; on Android a touch or stylus drag
    /// selects only when the field already had focus when the press went down.
    fn text_field_touch_drag_selects(&self, field: ElementId, kind: PointerDeviceKind) -> bool {
        let touch = matches!(
            kind,
            PointerDeviceKind::Touch
                | PointerDeviceKind::Unknown
                | PointerDeviceKind::Stylus
                | PointerDeviceKind::InvertedStylus
        );
        if !touch {
            return true;
        }
        match self.text_shortcut_platform {
            TextShortcutPlatform::Ios => false,
            TextShortcutPlatform::Android => match self.text_taps {
                Some(run) => run.field == field && run.was_focused,
                // An accepted finger drag from a focused editor consumes
                // its pending tap without synthesizing a tap callback.
                None => {
                    kind == PointerDeviceKind::Touch
                        && self.captured_text_field == Some(field)
                        && self.focused == Some(field)
                        && self.pending_mobile_text_touch.is_none()
                }
            },
            _ => true,
        }
    }

    /// Shows the focused editor's retained toolbar for its selection
    /// without synthesizing a pointer gesture.
    ///
    /// Returns false for an unfocused or missing editor, an already open
    /// toolbar, or a browser that owns the context menu.
    pub fn show_editable_text_toolbar(&mut self, field: ElementId) -> bool {
        self.adopt_external_focus_change();
        self.show_focused_editable_text_toolbar(field)
    }

    /// Hides a mounted editor's selection toolbar without changing its
    /// selection or focus. Pass `false` to keep any visible handles.
    pub fn hide_editable_text_toolbar(&mut self, field: ElementId, hide_handles: bool) {
        if self
            .editable_toolbar_restore
            .is_some_and(|restore| restore.field == field)
        {
            self.editable_toolbar_restore = None;
        }
        self.hide_text_field_toolbar_only(field);
        if hide_handles {
            self.hide_text_field_handles(field);
        }
    }

    pub(crate) fn show_flutter_editor_toolbar(&mut self) -> bool {
        self.focused
            .is_some_and(|field| self.show_focused_editable_text_toolbar(field))
    }

    fn show_focused_editable_text_toolbar(&mut self, field: ElementId) -> bool {
        // The browser owns programmatic editor menus by default, but the
        // canvas can explicitly relinquish that policy through its DOM host.
        let browser_owns_menu = cfg!(target_arch = "wasm32")
            && self
                .browser_selection
                .as_ref()
                .is_none_or(|browser| browser.menu_enabled());
        if browser_owns_menu || self.focused != Some(field) {
            return false;
        }
        let Some(menu) = self.tree.text_field_context_menu(field) else {
            return false;
        };
        if menu.is_showing() {
            return false;
        }
        let Some(anchors) = self.tree.editable_selection_toolbar_anchors(field) else {
            return false;
        };
        self.present_editable_toolbar(field, &menu, anchors)
    }

    fn present_editable_toolbar(
        &mut self,
        field: ElementId,
        menu: &Rc<incular_widgets::TextContextMenuState>,
        anchors: TextSelectionToolbarAnchors,
    ) -> bool {
        use incular_widgets::ToolbarOptions;

        if self.semantic_clipboard_editor == Some(field) {
            self.invalidate_semantic_clipboard();
        }
        // The browser advertises Paste optimistically: checking text at
        // menu opening would prompt for permission before Paste is chosen.
        // Other asynchronous hosts may still refresh a deferred menu item.
        let clipboard_presence = self
            .clipboard
            .uses_async_text_presence()
            .then(|| self.clipboard.can_offer_semantic_paste());
        let query = clipboard_presence == Some(false)
            && self.tree.text_field_is_editable(field)
            && self
                .tree
                .text_field_toolbar_policy(field)
                .is_some_and(|(legacy, options)| {
                    !legacy
                        && options
                            .is_none_or(|options| options == ToolbarOptions::EMPTY || options.paste)
                });
        let shown = menu.show_editable(
            anchors,
            self.text_field_context_menu_items(field, clipboard_presence),
        );
        self.frame_requested |= shown;
        if shown
            && matches!(
                self.text_shortcut_platform,
                TextShortcutPlatform::Android | TextShortcutPlatform::Ios
            )
            && let Some(offset) = self.tree.text_field_scroll_offset(field)
        {
            self.editable_toolbar_scroll = Some(EditableToolbarScroll { field, offset });
        }
        if query && let Some(presentation) = menu.editable_presentation() {
            let dispatcher = self.dispatcher();
            self.clipboard
                .query_text_presence(Box::new(move |has_text| {
                    if has_text {
                        dispatcher.dispatch(move |runtime| {
                            runtime.refresh_editable_paste_item(field, presentation, anchors);
                        });
                    }
                }));
        }
        shown
    }

    fn refresh_editable_paste_item(
        &mut self,
        field: ElementId,
        presentation: u64,
        anchors: TextSelectionToolbarAnchors,
    ) {
        self.adopt_external_focus_change();
        if self.focused != Some(field) || !self.tree.text_field_is_editable(field) {
            return;
        }
        let Some(menu) = self.tree.text_field_context_menu(field) else {
            return;
        };
        if menu.editable_presentation() != Some(presentation) {
            return;
        }
        let items = self.text_field_context_menu_items(field, Some(true));
        if items
            .iter()
            .any(|item| item.button_type() == ContextMenuButtonType::Paste)
        {
            self.frame_requested |= menu.show_editable(anchors, items);
        }
    }

    /// Shows the touch toolbar of `field` for the press at `position`, if the
    /// field has a context menu builder.
    fn show_text_field_touch_menu(&mut self, field: ElementId, position: Offset) {
        if let Some(menu) = self.tree.text_field_context_menu(field) {
            let anchors = self
                .tree
                .editable_selection_toolbar_anchors(field)
                .unwrap_or_else(|| TextSelectionToolbarAnchors::at(position));
            self.present_editable_toolbar(field, &menu, anchors);
        }
    }

    /// The spelling menu has its own caret-based placement.
    fn text_field_spell_menu_anchors(
        &self,
        field: ElementId,
        position: Offset,
    ) -> TextSelectionToolbarAnchors {
        self.tree.text_field_input_geometry(field).map_or(
            TextSelectionToolbarAnchors::at(position),
            |snapshot| {
                let caret = snapshot.caret_rect;
                TextSelectionToolbarAnchors {
                    primary_anchor: Offset::new(position.x, caret.origin.y),
                    secondary_anchor: Some(Offset::new(
                        position.x,
                        caret.origin.y + caret.size.height,
                    )),
                }
            },
        )
    }

    fn show_selectable_touch_menu(&mut self, label: ElementId, position: Offset) {
        if self.browser_owns_selectable_toolbar() {
            return;
        }
        if let Some(menu) = self.tree.selectable_text_context_menu(label) {
            let items = self.selectable_text_context_menu_items(label, position);
            if menu.show(TextSelectionToolbarAnchors::at(position), items) {
                self.active_selectable_toolbar = self.tree.selectable_text_region(label);
            }
        }
    }

    /// `onSingleLongTapEnd` and `_handleTouchLongPressEnd`: a started long
    /// press shows the context menu, for touch and stylus on text fields.
    pub(super) fn text_long_press_end(&mut self, position: Offset) {
        let Some(press) = self.text_long_press.take() else {
            return;
        };
        if !press.started {
            return;
        }
        match press.target {
            LongPressTarget::Field(field) => {
                self.hide_editable_magnifier(field);
                if !press.touch {
                    return;
                }
                self.show_text_field_touch_menu(field, position);
                self.show_text_field_handles(field);
            }
            LongPressTarget::FieldToolbar(field) => {
                // EditableText.showToolbar requires an active selection
                // overlay. In particular, it doesn't focus another editor.
                if self.focused == Some(field)
                    && self.focused_selection_overlay_ready.get()
                    && self.tree.text_field_has_selection_gesture_builder(field)
                {
                    self.show_text_field_touch_menu(field, position);
                }
            }
            LongPressTarget::Label(label) => {
                self.show_selectable_region_handles(label);
                self.show_selectable_touch_menu(label, position);
            }
        }
        self.frame_requested = true;
    }
    /// Mounted editor gesture routes are retained here rather than in the
    /// public raw PointerRouter. Unmounting or disabling their owner releases
    /// every pending route immediately, not on pointer-up or timeout.
    pub(super) fn reconcile_editor_pointer_routes(&mut self) {
        let invalid = |field| {
            !self.tree.awaiting_global_reattachment(field)
                && (!self.tree.is_text_field(field)
                    || !self.tree.can_request_focus(field)
                    || self.text_field_leaves_pointer_to_caller(field))
        };
        let long_press = self
            .text_long_press
            .is_some_and(|press| match press.target {
                LongPressTarget::Field(field) | LongPressTarget::FieldToolbar(field) => {
                    invalid(field)
                }
                LongPressTarget::Label(_) => false,
            });
        let tap = self.text_taps.is_some_and(|tap| invalid(tap.field));
        let scroll = self
            .editable_scroll_drag
            .as_ref()
            .is_some_and(|drag| invalid(drag.field));
        let restore = self
            .editable_toolbar_restore
            .is_some_and(|restore| invalid(restore.field));
        let handle = self
            .text_handle_drags
            .iter()
            .any(|drag| invalid(drag.field));
        let secondary = self
            .secondary_text_press
            .is_some_and(|press| invalid(press.field));
        if long_press {
            self.cancel_text_long_press();
        }
        if tap {
            self.text_taps = None;
        }
        if scroll {
            self.editable_scroll_drag = None;
        }
        if restore {
            self.editable_toolbar_restore = None;
        }
        if handle {
            self.cancel_text_handle_drag();
        }
        if secondary {
            self.secondary_text_press = None;
        }
    }

    pub(super) fn cancel_text_long_press(&mut self) {
        if let Some(press) = self.text_long_press.take()
            && press.started
            && let LongPressTarget::Field(field) = press.target
        {
            self.hide_editable_magnifier(field);
        }
    }
}

/// A direct finger drag in an editor's private viewport.
pub(crate) struct EditableScrollDrag {
    field: ElementId,
    axis: Axis,
    down: Offset,
    local_down: Offset,
    local_last: Offset,
    mapping: PointerLocalTransform,
    started: bool,
    remember_toolbar: bool,
    velocity: Option<VelocityTracker>,
}

pub(super) struct EditableScrollFling {
    field: ElementId,
    simulation: incular_scroll::FlingSimulation,
    started: Option<Instant>,
    expected: incular_scroll::ScrollMetrics,
    physics: incular_scroll::ScrollPhysics,
    activity: Option<(incular_scroll::OwnedActivity, u64)>,
}

impl EditableScrollFling {
    fn finish(self) {
        if let Some((activity, _)) = self.activity {
            activity.finish();
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct EditableToolbarRestore {
    field: ElementId,
    revisions: (u64, u64),
    after_drag: bool,
}

/// Last painted viewport offset while a mobile toolbar is open. A
/// controller jump has no pointer drag for the runtime to observe.
#[derive(Clone, Copy)]
pub(crate) struct EditableToolbarScroll {
    field: ElementId,
    offset: Offset,
}

impl Runtime {
    pub(super) fn sync_editable_toolbar_viewport(&mut self) -> bool {
        let Some(previous) = self.editable_toolbar_scroll else {
            return false;
        };
        let field = previous.field;
        let current = self
            .tree
            .text_field_toolbar_state(field)
            .filter(|menu| menu.is_showing())
            .and_then(|_| self.tree.text_field_scroll_offset(field))
            .filter(|_| {
                self.focused == Some(field)
                    && matches!(
                        self.text_shortcut_platform,
                        TextShortcutPlatform::Android | TextShortcutPlatform::Ios
                    )
            });
        self.editable_toolbar_scroll =
            current.map(|offset| EditableToolbarScroll { field, offset });
        if current.is_none_or(|current| current == previous.offset) {
            return false;
        }
        // A controller jump closes the mobile toolbar even when both
        // selection endpoints are still visible. Unlike a touch scroll,
        // it does not acquire the gesture lease that can restore the menu.
        self.hide_text_field_toolbar_only(field);
        true
    }

    pub(super) fn begin_editable_scroll_drag(
        &mut self,
        field: ElementId,
        position: Offset,
        toolbar_was_visible: bool,
    ) {
        let ios = self.text_shortcut_platform == TextShortcutPlatform::Ios;
        let Some(axis) = self.tree.editable_touch_scroll_axis(field, ios) else {
            return;
        };
        if self
            .editable_scroll_fling
            .as_ref()
            .is_some_and(|fling| fling.field == field)
            && let Some(fling) = self.editable_scroll_fling.take()
        {
            fling.finish();
        }
        let Some(mapping) = self.tree.editable_scroll_pointer_mapping(field) else {
            return;
        };
        let Some(local_down) = mapping.map_point(position) else {
            return;
        };
        let velocity = (ios && axis.is_vertical()).then(|| {
            let mut tracker = VelocityTracker::new(VelocityTrackerKind::IosScrollViewFling);
            let _ = tracker.try_add_position(self.input_now(), local_down);
            tracker
        });
        self.editable_scroll_drag = Some(EditableScrollDrag {
            field,
            axis,
            down: position,
            local_down,
            local_last: local_down,
            mapping,
            started: false,
            remember_toolbar: toolbar_was_visible,
            velocity,
        });
    }

    pub(super) fn move_editable_scroll_drag(&mut self, position: Offset) -> bool {
        let Some(mut drag) = self.editable_scroll_drag.take() else {
            return false;
        };
        let Some(local) = drag.mapping.map_point(position) else {
            self.editable_scroll_drag = Some(drag);
            return false;
        };
        if let Some(tracker) = drag.velocity.as_mut() {
            let _ = tracker.try_add_position(self.input_now(), local);
        }
        if !drag.started {
            let delta = position - drag.down;
            let (main, cross) = if drag.axis.is_vertical() {
                (delta.y.abs(), delta.x.abs())
            } else {
                (delta.x.abs(), delta.y.abs())
            };
            if self.text_long_press.is_some_and(|press| press.started)
                || (cross >= main && cross > TOUCH_SLOP)
            {
                return false;
            }
            if main <= TOUCH_SLOP || main <= cross {
                self.editable_scroll_drag = Some(drag);
                return false;
            }
            drag.started = true;
            if self.tree.editable_drag_start_behavior(drag.field) == Some(DragStartBehavior::Start)
            {
                drag.local_last = local;
            }
            self.frame_requested = true;
            self.cancel_pending_mobile_text_touch();
            self.captured_text_field = None;
            self.text_taps = None;
            self.cancel_text_long_press();
            if drag.remember_toolbar
                && let Some(controller) = self.tree.text_controller(drag.field)
            {
                self.editable_toolbar_restore = Some(EditableToolbarRestore {
                    field: drag.field,
                    revisions: controller.revisions(),
                    after_drag: false,
                });
            }
            self.hide_text_field_toolbar_only(drag.field);
        }
        self.frame_requested |=
            self.tree
                .editable_drag_scroll_by(drag.field, drag.axis, drag.local_last - local);
        drag.local_last = local;
        self.editable_scroll_drag = Some(drag);
        true
    }

    pub(super) fn editable_user_scroll_active(&self, field: ElementId) -> bool {
        self.editable_scroll_drag
            .as_ref()
            .is_some_and(|drag| drag.field == field && drag.started)
            || self
                .editable_scroll_fling
                .as_ref()
                .is_some_and(|fling| fling.field == field)
    }

    pub(super) fn finish_editable_scroll_drag(&mut self, released: bool) -> bool {
        let Some(drag) = self.editable_scroll_drag.take().filter(|drag| drag.started) else {
            return false;
        };
        if released && let Some(tracker) = drag.velocity.as_ref() {
            self.start_editable_scroll_fling(drag.field, tracker, drag.local_down, drag.local_last);
        }
        if let Some(restore) = self.editable_toolbar_restore.as_mut()
            && drag.field == restore.field
        {
            restore.after_drag = true;
        }
        self.frame_requested = true;
        true
    }

    fn start_editable_scroll_fling(
        &mut self,
        field: ElementId,
        tracker: &VelocityTracker,
        local_down: Offset,
        local_last: Offset,
    ) {
        let Some((metrics, physics, controller)) =
            self.tree.editable_vertical_fling_position(field)
        else {
            return;
        };
        let Ok(estimate) = tracker.try_velocity_at(self.input_now()) else {
            return;
        };
        let speed = -estimate.pixels_per_second.y;
        if !speed.is_finite()
            || speed.abs() <= physics.min_fling_velocity()
            || (local_last.y - local_down.y).abs() <= physics.min_fling_distance()
            || (speed < 0. && metrics.pixels <= metrics.min_scroll_extent)
            || (speed > 0. && metrics.pixels >= metrics.max_scroll_extent)
            || controller
                .as_ref()
                .is_some_and(|controller| controller.is_scrolling())
        {
            return;
        }
        let limit = physics.max_fling_velocity();
        let Some(simulation) = physics.release_for_metrics(metrics, speed.clamp(-limit, limit))
        else {
            return;
        };
        let activity = if let Some(controller) = controller {
            let revision = controller.revision();
            let activity = controller.start_owned_activity(incular_scroll::ActivityOrigin::Drag);
            if !activity.is_current()
                || controller.revision() != revision
                || controller.offset() != metrics.pixels
            {
                activity.finish();
                return;
            }
            Some((activity, revision))
        } else {
            None
        };
        if let Some(previous) = self.editable_scroll_fling.replace(EditableScrollFling {
            field,
            simulation,
            started: None,
            expected: metrics,
            physics,
            activity,
        }) {
            previous.finish();
        }
    }

    pub(super) fn pump_editable_scroll_fling(
        &mut self,
        now: Instant,
        animations_disabled: bool,
    ) -> bool {
        let Some(mut fling) = self.editable_scroll_fling.take() else {
            return false;
        };
        if animations_disabled || self.text_shortcut_platform != TextShortcutPlatform::Ios {
            fling.finish();
            return false;
        }
        let Some((metrics, physics, controller)) =
            self.tree.editable_vertical_fling_position(fling.field)
        else {
            fling.finish();
            return false;
        };
        let owned = fling
            .activity
            .as_ref()
            .map(|(activity, _)| activity.controller());
        if metrics != fling.expected
            || physics != fling.physics
            || controller.as_ref() != owned
            || fling.activity.as_ref().is_some_and(|(activity, revision)| {
                !activity.is_current() || activity.controller().revision() != *revision
            })
        {
            fling.finish();
            return false;
        }
        let started = *fling.started.get_or_insert(now);
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        let sample = fling.simulation.x(elapsed);
        if !sample.is_finite() {
            fling.finish();
            return false;
        }
        let pixels = sample.clamp(metrics.min_scroll_extent, metrics.max_scroll_extent);
        if let Some((activity, revision)) = fling.activity.as_mut() {
            let velocity = fling.simulation.dx(elapsed);
            activity.set_velocity(velocity);
            let Some(committed) = activity.drive_simulation_sample(sample, velocity) else {
                return false;
            };
            if !activity.is_current() || activity.controller().revision() != committed.revision {
                fling.finish();
                return false;
            }
            *revision = committed.revision;
            fling.expected.pixels = committed.offset;
        } else if pixels != metrics.pixels {
            if !self
                .tree
                .apply_editable_vertical_fling_sample(fling.field, pixels)
            {
                return false;
            }
            fling.expected.pixels = pixels;
        }
        if sample != pixels || fling.simulation.is_done(elapsed) {
            fling.finish();
            return false;
        }
        self.editable_scroll_fling = Some(fling);
        true
    }

    pub(super) fn restore_editable_toolbar_after_scroll(&mut self) -> bool {
        let Some(restore) = self.editable_toolbar_restore else {
            return false;
        };
        let current = self
            .tree
            .text_controller(restore.field)
            .map(|controller| controller.revisions());
        if self.focused != Some(restore.field) || current != Some(restore.revisions) {
            self.editable_toolbar_restore = None;
            return false;
        }
        if !restore.after_drag || self.editable_user_scroll_active(restore.field) {
            return false;
        }
        if self
            .tree
            .editable_toolbar_selection_is_visible(restore.field)
        {
            self.editable_toolbar_restore = None;
            return self.show_flutter_editor_toolbar();
        }
        false
    }
}

/// A press on one of the focused field's visible selection handles, from
/// touch down to lift. Flutter `_SelectionHandleOverlay`'s pan gesture feeds
/// the `TextSelectionOverlay` drag handlers, and the knob's tap is
/// `TextSelectionHandleControls` calling `onSelectionHandleTapped`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextHandleDrag {
    stream: (u64, u64),
    field: ElementId,
    kind: PointerDeviceKind,
    admitted: bool,
    /// Which selection boundary is pressed, independently of its artwork.
    handle: TextSelectionHandleEndpoint,
    down_position: Offset,
    /// The press landed on the handle's drawn knob, where its tap lives.
    on_knob: bool,
    /// The contact's global y, snapped to whole lines
    /// (`_startHandleDragPosition` / `_endHandleDragPosition`).
    drag_y: f32,
    /// Distance from `drag_y` to the centre of the handle's line
    /// (`_startHandleDragTarget` / `_endHandleDragTarget`).
    target: f32,
    /// The selection when the press began (`_dragStartSelection`, used on
    /// Apple platforms).
    start_selection: TextSelection,
    /// Whether the press moved past touch slop, so it is a drag and not a tap.
    started: bool,
    /// While the field behind the handle's padding competes for the press:
    /// how far the press must move for the handle to win.
    contested: Option<f32>,
}

impl Runtime {
    /// The focused field and the handle a touch or stylus press at `position`
    /// lands on, if any. Pointer routing asks this before dismissing
    /// transients: a handle belongs to its field, as Flutter's tap region
    /// groups a text field with its handles and toolbar.
    pub(super) fn text_handle_under(
        &self,
        position: Offset,
        kind: PointerDeviceKind,
    ) -> Option<(ElementId, TextSelectionHandleEndpoint)> {
        if !selection_handle_accepts_device(kind) {
            return None;
        }
        let field = self
            .focused
            .filter(|field| self.tree.is_text_field(*field))?;
        let state = self.tree.text_field_selection_handles(field)?;
        Some((field, state.hit_test_endpoint(position)?))
    }

    fn editable_grip_permitted(&self, stream: (u64, u64)) -> bool {
        !self.serialize_touch_handle_grips()
            || !self.text_handle_drags.iter().any(|drag| {
                drag.stream != stream
                    && drag.admitted
                    && drag.started
                    && drag.kind == PointerDeviceKind::Touch
            })
    }

    pub(super) fn route_captured_text_handle(
        &mut self,
        event: incular_gestures::RawPointerEvent,
    ) -> Option<ElementId> {
        let stream = (event.device, event.pointer);
        let index = self
            .text_handle_drags
            .iter()
            .position(|drag| drag.stream == stream)?;
        let field = self.text_handle_drags[index].field;
        if self.text_handle_drags[index].contested.is_some()
            && !self.contest_text_handle_press(index, event)
        {
            return None;
        }
        match event.phase {
            PointerPhase::Move => self.text_handle_drag_move(index, event.position),
            PointerPhase::Up if event.buttons & incular_core::PRIMARY_POINTER_BUTTON == 0 => {
                self.text_handle_drag_end(index, event.position);
            }
            PointerPhase::Cancel => {
                self.text_handle_drags.remove(index);
                if self.text_handle_drags.is_empty() {
                    self.frame_requested |= self.tree.hide_text_field_magnifier(field);
                }
            }
            _ => return None,
        }
        Some(field)
    }

    /// Lets a handle whose padding was pressed compete with the field behind
    /// it. Returns whether the handle now owns the press.
    ///
    /// The handle's pan sees each event first but must travel the pan slop,
    /// so the field's scroll, long press or horizontal drag can win before.
    fn contest_text_handle_press(
        &mut self,
        index: usize,
        event: incular_gestures::RawPointerEvent,
    ) -> bool {
        let drag = &mut self.text_handle_drags[index];
        let field = drag.field;
        let delta = event.position - drag.down_position;
        let field_won = self.text_long_press.is_some_and(|press| press.started)
            || self
                .editable_scroll_drag
                .as_ref()
                .is_some_and(|scroll| scroll.field == field && scroll.started);
        if field_won || event.phase != PointerPhase::Move {
            // A release leaves the field its tap.
            self.text_handle_drags.remove(index);
            return false;
        }
        if drag
            .contested
            .is_some_and(|slop| delta.x.hypot(delta.y) <= slop)
        {
            return false;
        }
        drag.contested = None;
        self.cancel_pending_mobile_text_touch();
        self.cancel_text_long_press();
        self.captured_text_field = None;
        self.text_taps = None;
        self.editable_scroll_drag = None;
        true
    }

    /// Whether the field must not yet follow a drag that began in the padding
    /// of its handle. Android's horizontal drag wins at the touch slop, before
    /// the handle's pan; on other platforms the handle wins.
    pub(super) fn text_handle_withholds_drag(
        &mut self,
        stream: (u64, u64),
        position: Offset,
    ) -> bool {
        let Some(index) = self
            .text_handle_drags
            .iter()
            .position(|drag| drag.stream == stream && drag.contested.is_some())
        else {
            return false;
        };
        let drag = self.text_handle_drags[index];
        let field_won = self.text_shortcut_platform == TextShortcutPlatform::Android
            && (position.x - drag.down_position.x).abs() > TOUCH_SLOP
            && self.text_field_touch_drag_selects(drag.field, drag.kind);
        if field_won {
            self.text_handle_drags.remove(index);
        }
        !field_won
    }

    /// Starts a handle drag when a touch or stylus press lands on a visible
    /// handle of the focused field, and returns the field if the handle owns
    /// the press: then it neither moves focus nor starts a long press.
    ///
    /// The padding around the knob is translucent in Flutter, so `behind`, the
    /// field hit there, also gets the press and competes for it.
    pub(super) fn text_handle_press(
        &mut self,
        stream: (u64, u64),
        position: Offset,
        kind: PointerDeviceKind,
        behind: Option<ElementId>,
    ) -> Option<ElementId> {
        let (field, handle) = self.text_handle_under(position, kind)?;
        if self
            .text_handle_drags
            .iter()
            .any(|drag| drag.stream == stream || (drag.field == field && drag.handle == handle))
        {
            return Some(field);
        }
        let handles_state = self.tree.text_field_selection_handles(field)?;
        let geometry = handles_state.handles()?.endpoint(handle)?;
        // `_handleSelectionEndHandleDragStart`: aim at the centre of the line
        // the handle points to, not at the handle itself.
        let centre = geometry.anchor.y - geometry.line_height / 2.0;
        let start_selection = self
            .tree
            .text_controller(field)
            .map_or(TextSelection::collapsed(0), |controller| {
                controller.selection()
            });
        let on_knob = handles_state.knob_contains(handle, position);
        let contested =
            (!on_knob && behind == Some(field) && !self.text_field_leaves_pointer_to_caller(field))
                .then(|| {
                    // `eagerlyAcceptDragWhenCollapsed`: a touch slop of one pixel.
                    let eager = handle == TextSelectionHandleEndpoint::Collapsed
                        && self.text_shortcut_platform == TextShortcutPlatform::Ios;
                    if eager { 2.0 } else { PAN_SLOP }
                });
        // Padding outside the field is drag-only: the drag can accept
        // immediately when there is no competing tap on the visible knob.
        let admitted = self.editable_grip_permitted(stream);
        let started = admitted
            && !on_knob
            && contested.is_none()
            && self.tree.text_field_has_magnifier(field);
        if started {
            self.start_text_handle_magnifier(field, position, centre);
        }
        self.text_handle_drags.push(TextHandleDrag {
            stream,
            field,
            kind,
            admitted,
            handle,
            down_position: position,
            on_knob,
            drag_y: position.y,
            target: centre - position.y,
            start_selection,
            started,
            contested,
        });
        contested.is_none().then_some(field)
    }

    /// Advances a handle drag on pointer move. Movement inside touch slop is
    /// not yet a drag, so a tap on the handle can still be recognised.
    fn text_handle_drag_move(&mut self, index: usize, position: Offset) {
        let mut drag = self.text_handle_drags[index];
        if !self.editable_grip_permitted(drag.stream) {
            return;
        }
        if !drag.admitted {
            let Some(geometry) = self
                .tree
                .text_field_selection_handles(drag.field)
                .and_then(|state| state.handles())
                .and_then(|handles| handles.endpoint(drag.handle))
            else {
                self.text_handle_drags.remove(index);
                return;
            };
            // The editable engine uses absolute X and a line-relative Y.
            // A waiting grip starts against the newly current selection.
            drag.admitted = true;
            drag.started = true;
            drag.start_selection = self
                .tree
                .text_controller(drag.field)
                .map_or(TextSelection::collapsed(0), |controller| {
                    controller.selection()
                });
            drag.drag_y = position.y;
            drag.target = geometry.anchor.y - geometry.line_height * 0.5 - position.y;
            self.start_text_handle_magnifier(drag.field, position, drag.drag_y + drag.target);
        }
        if !drag.started {
            let delta = position - drag.down_position;
            if delta.x.hypot(delta.y) <= TOUCH_SLOP {
                return;
            }
            drag.started = true;
            if self.tree.editable_drag_start_behavior(drag.field) == Some(DragStartBehavior::Start)
            {
                let center = drag.drag_y + drag.target;
                drag.drag_y = position.y;
                drag.target = center - position.y;
            }
            // `_handleSelectionStartHandleDragStart` hides the toolbar while
            // the handle moves; `_handleAnyDragEnd` shows it again.
            self.start_text_handle_magnifier(drag.field, position, drag.drag_y + drag.target);
        }
        if let Some(next_y) = self
            .tree
            .editable_handle_drag_y(drag.field, position, drag.drag_y)
        {
            drag.drag_y = next_y;
            let target = Offset::new(position.x, drag.drag_y + drag.target);
            self.text_handle_select(&drag, target, self.input_now());
            self.frame_requested |= self
                .tree
                .update_text_field_magnifier(drag.field, position, target);
        }
        self.text_handle_drags[index] = drag;
        self.frame_requested = true;
    }

    fn start_text_handle_magnifier(&mut self, field: ElementId, position: Offset, centre: f32) {
        if let Some(menu) = self.tree.text_field_context_menu(field) {
            self.frame_requested |= menu.hide();
        }
        self.frame_requested |=
            self.tree
                .update_text_field_magnifier(field, position, Offset::new(position.x, centre));
    }

    pub(super) fn cancel_text_handle_drag(&mut self) {
        for drag in self.text_handle_drags.drain(..) {
            self.frame_requested |= self.tree.hide_text_field_magnifier(drag.field);
        }
    }

    /// The selection update of `_handleSelectionEndHandleDragUpdate` and
    /// `_handleSelectionStartHandleDragUpdate`. Apple platforms anchor on
    /// the drag-start selection and never invert it; the others keep the
    /// handles from crossing or collapsing.
    fn text_handle_select(&mut self, drag: &TextHandleDrag, target: Offset, now: Instant) {
        let Some((offset, affinity)) = self.tree.text_field_position_at(drag.field, target) else {
            return;
        };
        let Some(controller) = self.tree.text_controller(drag.field) else {
            return;
        };
        let current = controller.selection();
        let next = if matches!(
            self.text_shortcut_platform,
            TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
        ) {
            let start = drag.start_selection;
            if start.is_collapsed() {
                TextSelection::collapsed(offset)
            } else {
                let normalized = start.extent >= start.base;
                match (drag.handle, normalized) {
                    (TextSelectionHandleEndpoint::End, true) => {
                        TextSelection::new(start.base, offset)
                    }
                    (TextSelectionHandleEndpoint::End, false) => {
                        TextSelection::new(start.extent, offset)
                    }
                    (_, true) => TextSelection::new(start.extent, offset),
                    (_, false) => TextSelection::new(start.base, offset),
                }
            }
        } else if current.is_collapsed() {
            TextSelection::collapsed(offset)
        } else {
            let next = match drag.handle {
                TextSelectionHandleEndpoint::End => TextSelection::new(current.base, offset),
                _ => TextSelection::new(offset, current.extent),
            };
            // Flutter: do not allow order swapping.
            if next.base >= next.extent {
                return;
            }
            next
        };
        let previous = self.observed_editor_selection(drag.field);
        self.tree.text_field_select(drag.field, next, affinity, now);
        self.report_editor_selection_delta(drag.field, previous, SelectionChangedCause::Drag);
        // On non-Apple platforms Flutter reveals whichever endpoint moved,
        // checking the base first. The usual extent-following caret reveal
        // would otherwise undo the scroll toward a moved leading handle.
        if current.base != next.base
            && !matches!(
                self.text_shortcut_platform,
                TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
            )
            && controller.selection() == next
            && self
                .tree
                .text_controller(drag.field)
                .is_some_and(|mounted| mounted == controller)
        {
            self.frame_requested |= self
                .tree
                .text_field_bring_position_into_view(drag.field, next.base, affinity);
            self.preserve_selection_scroll(drag.field, &controller);
        }
    }

    /// Ends a handle press. A tap on any knob reaches the app callback.
    /// Without one, a collapsed handle toggles the touch toolbar; a drag
    /// shows it again when the selection is not collapsed.
    fn text_handle_drag_end(&mut self, index: usize, position: Offset) {
        let drag = self.text_handle_drags.remove(index);
        if !drag.admitted || !self.text_handle_drags.is_empty() {
            return;
        }
        let _ = self.tree.hide_text_field_magnifier(drag.field);
        self.frame_requested = true;
        if !drag.started {
            let delta = position - drag.down_position;
            if drag.on_knob
                && delta.x.hypot(delta.y) <= TOUCH_SLOP
                && !self
                    .tree
                    .dispatch_text_selection_handle_tap(drag.field, |error| {
                        self.report_editing_callback_error(error);
                    })
                && drag.handle == TextSelectionHandleEndpoint::Collapsed
            {
                self.text_field_toggle_toolbar(drag.field, drag.down_position);
            }
            return;
        }
        let collapsed = self
            .tree
            .text_controller(drag.field)
            .is_none_or(|controller| controller.selection().is_collapsed());
        if !collapsed {
            self.show_text_field_touch_menu(drag.field, position);
        }
    }

    /// `EditableTextState.toggleToolbar` with the default `hideHandles`:
    /// closes the toolbar and handles when the toolbar shows, else shows it.
    fn text_field_toggle_toolbar(&mut self, field: ElementId, position: Offset) {
        let showing = self
            .tree
            .text_field_toolbar_state(field)
            .is_some_and(|menu| menu.is_showing());
        if showing {
            self.hide_text_field_overlays(field);
        } else {
            self.show_text_field_touch_menu(field, position);
        }
    }
}

/// Dart's `String.trim` treats Unicode whitespace and U+FEFF as blank.
/// Use that only for eligibility; the host must receive the whole selection.
fn adaptive_selected_text(text: &str, selection: std::ops::Range<usize>) -> Option<&str> {
    text.get(selection).filter(|selected| {
        !selected
            .trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}')
            .is_empty()
    })
}

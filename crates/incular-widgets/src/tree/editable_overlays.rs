//! Selection accessories belong to a mounted editor, but they must not sit
//! above it in the element tree: adding a portal is not a new editable.

use std::{cell::Cell, rc::Rc};

use super::{
    ElementId, FramePhase, RenderKind, RetainedState, TextFieldSpec, TreeError, Widget, WidgetKind,
    WidgetTree,
};
use crate::{
    Positioned, SelectionHandleType, Stack, StackFit, TextMagnifierConfiguration,
    context_menu::{EditableTextContextMenuBuilder, TextContextMenuState, editable_toolbar_portal},
    magnifier::{TextMagnifierState, editable_magnifier_portal},
    text_selection_handles::{
        HandleOverlayBuilder, TextSelectionHandleLayout, TextSelectionHandlesState,
        editable_handles_portal,
    },
};
use incular_config::Constraints;
use incular_core::Size;

pub(super) struct EditableOverlayConfiguration {
    pub(super) menu: Option<EditableTextContextMenuBuilder>,
    pub(super) spell: Option<EditableTextContextMenuBuilder>,
    pub(super) handles: Option<HandleOverlayBuilder>,
    pub(super) layout: Option<TextSelectionHandleLayout>,
    pub(super) magnifier: TextMagnifierConfiguration,
}

impl EditableOverlayConfiguration {
    pub(super) fn is_empty(&self) -> bool {
        self.menu.is_none()
            && self.spell.is_none()
            && self.handles.is_none()
            && !self.magnifier.has_builder()
    }

    fn collapsed_layout(&self) -> TextSelectionHandleLayout {
        self.layout
            .unwrap_or_else(|| TextSelectionHandleLayout::standard(SelectionHandleType::Collapsed))
    }
}

pub(super) struct MountedEditableOverlays {
    revision: Rc<Cell<u64>>,
    key: incular_core::UniqueKey,
    pub(super) child: Widget,
}

/// Compose the extra subtree only when its editor is actually mounted.
/// A cloned descriptor never shares menu ownership or visible handles
/// with a different editor, even if both use the same text controller.
pub(super) fn prepare(widget: &mut Widget, previous: Option<&Widget>) {
    let previous = match previous.map(Widget::kind) {
        Some(WidgetKind::TextField(spec)) => Some(spec.as_ref()),
        _ => None,
    };
    if matches!(widget.kind(), WidgetKind::TextField(spec) if spec.overlay_config.is_some())
        || previous.is_some_and(|spec| spec.mounted_overlays.is_some())
    {
        if let WidgetKind::TextField(spec) = widget.kind_mut() {
            configure(spec, previous);
        }
    }
}

fn configure(spec: &mut TextFieldSpec, previous: Option<&TextFieldSpec>) {
    let old_menu = previous.and_then(|old| old.context_menu.as_ref());
    let Some(config) = spec.overlay_config.clone() else {
        if let Some(menu) = old_menu {
            menu.dispose();
        }
        return;
    };
    if let Some(previous) = previous
        && let Some(old_config) = &previous.overlay_config
        && Rc::ptr_eq(old_config, &config)
        && previous.mounted_overlays.is_some()
    {
        spec.mounted_overlays = previous.mounted_overlays.clone();
        spec.context_menu = previous.context_menu.clone();
        spec.selection_handles = previous.selection_handles.clone();
        spec.text_magnifier = previous.text_magnifier.clone();
        return;
    }
    let previous_mount = previous.and_then(|old| old.mounted_overlays.as_ref());
    let revision = previous_mount
        .map(|old| old.revision.clone())
        .unwrap_or_default();
    let key = previous_mount.map(|old| old.key).unwrap_or_default();
    let menu = if config.menu.is_some() || config.spell.is_some() {
        let state = old_menu
            .cloned()
            .unwrap_or_else(|| Rc::new(TextContextMenuState::new(revision.clone())));
        if let Some(current) = state.menu()
            && if current.spell_check_span().is_some() {
                config.spell.is_none()
            } else {
                config.menu.is_none()
            }
        {
            state.hide();
        }
        Some(state)
    } else {
        if let Some(menu) = old_menu {
            menu.dispose();
        }
        None
    };
    let handles = config.handles.as_ref().map(|_| {
        let state = previous
            .and_then(|old| old.selection_handles.clone())
            .unwrap_or_else(|| {
                Rc::new(TextSelectionHandlesState::new(
                    revision.clone(),
                    config.collapsed_layout(),
                ))
            });
        state.configure_magnifier(config.magnifier.has_builder());
        state
    });
    let magnifier = if let Some(handles) = &handles {
        handles.magnifier()
    } else if config.magnifier.has_builder() {
        previous
            .filter(|old| old.selection_handles.is_none())
            .and_then(|old| old.text_magnifier.clone())
            .or_else(|| Some(Rc::new(TextMagnifierState::new(revision.clone()))))
    } else {
        None
    };
    spec.context_menu = menu.clone();
    spec.selection_handles = handles.clone();
    spec.text_magnifier = magnifier.clone();
    let child = Widget::stateful_builder(revision.clone(), move |_| {
        let position = |portal| -> Widget {
            Positioned::new(portal)
                .left(0.)
                .top(0.)
                .width(0.)
                .height(0.)
                .into()
        };
        let mut children = Vec::with_capacity(2);
        if let Some(menu) = &menu {
            children.push(
                position(editable_toolbar_portal(
                    menu,
                    config.menu.as_ref(),
                    config.spell.as_ref(),
                ))
                .with_key(0_u64),
            );
        }
        if let (Some(handles), Some(builder)) = (&handles, &config.handles) {
            children.push(
                position(editable_handles_portal(
                    handles,
                    builder,
                    config.collapsed_layout(),
                    &config.magnifier,
                ))
                .with_key(1_u64),
            );
        } else if let Some(magnifier) = &magnifier {
            children.push(
                position(editable_magnifier_portal(magnifier, &config.magnifier)).with_key(2_u64),
            );
        }
        Stack::new(children)
            .fit(StackFit::Passthrough)
            .clip_behavior(incular_config::Clip::None)
            .into()
    })
    .with_key(key);
    spec.mounted_overlays = Some(Rc::new(MountedEditableOverlays {
        revision,
        key,
        child,
    }));
}

struct RegionAccessories {
    menu: Rc<TextContextMenuState>,
    handles: Rc<TextSelectionHandlesState>,
}

impl RetainedState for RegionAccessories {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.menu.dispose();
    }

    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        self.menu.rebind_revision(revision.clone());
        self.handles.rebind_revision(revision);
    }
}

/// Give both accessories one retained owner and one ordered set of children.
/// The handle portals are built and painted first; the toolbar is above them
/// even when a release makes all three visible in the same frame.
pub(super) fn with_region_accessories(
    child: impl Fn(Rc<TextContextMenuState>, Rc<TextSelectionHandlesState>) -> Widget + 'static,
    menu_builder: EditableTextContextMenuBuilder,
    handle_builder: crate::TextSelectionHandleBuilder,
    magnifier: TextMagnifierConfiguration,
) -> Widget {
    let collapsed = TextSelectionHandleLayout::standard(SelectionHandleType::Collapsed);
    let handle_builder = HandleOverlayBuilder::Individual(handle_builder);
    Widget::mount_scoped_builder(
        move |revision| RegionAccessories {
            menu: Rc::new(TextContextMenuState::new(revision.clone())),
            handles: Rc::new(TextSelectionHandlesState::new(revision, collapsed)),
        },
        move |state, _| {
            let position = |portal| {
                Positioned::new(portal).left(0.).top(0.).width(0.).height(0.).into()
            };
            Stack::new([
                child(state.menu.clone(), state.handles.clone()),
                position(editable_handles_portal(
                    &state.handles,
                    &handle_builder,
                    collapsed,
                    &magnifier,
                )),
                position(editable_toolbar_portal(&state.menu, Some(&menu_builder), None)),
            ])
            .fit(StackFit::Passthrough)
            .clip_behavior(incular_config::Clip::None)
            .into()
        },
    )
}

pub(super) fn dispose(widget: &Widget) {
    if let WidgetKind::TextField(spec) = widget.kind()
        && spec.mounted_overlays.is_some()
        && let Some(menu) = &spec.context_menu
    {
        menu.dispose();
    }
}

impl WidgetTree {
    pub(super) fn is_editable_overlay_layout_boundary(&self, id: super::RenderObjectId) -> bool {
        let Some(node) = self.renders.get(id.0) else { return false };
        if !matches!(node.object.kind(), RenderKind::LayoutBuilder) {
            return false;
        }
        node.parent.and_then(|parent| self.renders.get(parent.0)).is_some_and(|parent| {
            matches!(parent.object.kind(), RenderKind::TextField(field) if field.has_editable_overlays)
                && parent.children.last() == Some(&id)
        })
    }

    /// Updates the editor's zero-sized accessories after their positions
    /// were sampled from this frame's settled layout. The editor itself
    /// does not relayout and clean accessories do no work.
    #[doc(hidden)]
    pub fn refresh_editable_overlay_for_presentation(
        &mut self,
        field: ElementId,
        view: Constraints,
    ) -> Result<bool, TreeError> {
        let Some(editor) = self.render_id(field).and_then(|id| self.renders.get(id.0)) else {
            return Ok(false);
        };
        if !matches!(editor.object.kind(), RenderKind::TextField(field) if field.has_editable_overlays)
        {
            return Ok(false);
        }
        let Some(&overlay) = editor.children.last() else {
            return Ok(false);
        };
        let Some(element) = self
            .element_for_render(overlay)
            .and_then(|id| self.elements.get(id.0))
        else {
            return Ok(false);
        };
        let WidgetKind::LayoutBuilder {
            revision: Some(revision),
            ..
        } = element.widget.kind()
        else {
            return Ok(false);
        };
        if revision.get() == element.layout_builder_revision() {
            return Ok(false);
        }
        let _guard = self.guard_phase_root(FramePhase::Layout);
        let slot = Constraints::tight(Size::ZERO);
        self.reconcile_retained_builder_before_layout(overlay, slot)?;
        self.layout_render(overlay, slot)?;
        self.resolve_transient_placements(view)?;
        Ok(true)
    }
}

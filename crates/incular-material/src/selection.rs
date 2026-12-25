//! Material adapters for retained selection controls and sliders.

#[path = "selection/checkbox_radio.rs"]
mod checkbox_radio;
#[path = "selection/slider_range.rs"]
mod slider_range;
#[path = "selection/switch.rs"]
mod switch;
#[path = "selection/vocabulary.rs"]
mod vocabulary;

use crate::material_theme::SelectionControlThemes;
use incular_controls::ControlTheme;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub use checkbox_radio::*;
pub use slider_range::*;
pub use switch::*;
pub use vocabulary::*;

/// The control theme a selection control builds with, and the Material themes
/// it was resolved from. Controls below one theme share one copy.
fn resolved_control_theme(
    context: &incular_widgets::BuildContext<'_>,
) -> (Rc<ControlTheme>, Option<Rc<SelectionControlThemes>>) {
    struct Resolved {
        controls: Weak<ControlTheme>,
        selection: Option<Weak<SelectionControlThemes>>,
        theme: Rc<ControlTheme>,
    }
    thread_local! {
        /// The last answer. The weak handles keep the addresses they compare
        /// from being reused.
        static LAST: RefCell<Option<Resolved>> = const { RefCell::new(None) };
    }
    let controls = incular_controls::current_control_theme(context);
    let selection = context.depend_on_shared::<SelectionControlThemes>();
    let known = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|last| {
                last.controls.as_ptr() == Rc::as_ptr(&controls)
                    && last.selection.as_ref().map(Weak::as_ptr)
                        == selection.as_ref().map(Rc::as_ptr)
            })
            .map(|last| Rc::clone(&last.theme))
    });
    let theme = known.unwrap_or_else(|| {
        let theme = Rc::new(resolve_control_theme(&controls, selection.as_deref()));
        LAST.set(Some(Resolved {
            controls: Rc::downgrade(&controls),
            selection: selection.as_ref().map(Rc::downgrade),
            theme: Rc::clone(&theme),
        }));
        theme
    });
    (theme, selection)
}

fn resolve_control_theme(
    controls: &ControlTheme,
    selection: Option<&SelectionControlThemes>,
) -> ControlTheme {
    let mut controls = controls.clone();
    // Flutter's Material 3 defaults: `_SwitchConfigM3` (a 52x32 track, a
    // 16 px thumb that grows to 24 px when on), `_CheckboxDefaultsM3`'s
    // 2 px corner radius and `_SliderDefaultsM3Year2023` (a 4 px track,
    // `RoundSliderThumbShape`'s 10 px radius).
    controls.switch.width = 52.0;
    controls.switch.height = 32.0;
    controls.switch.thumb_size = 16.0;
    controls.switch.active_thumb_size = 24.0;
    controls.checkbox.radius = 2.0;
    controls.slider.track_height = 4.0;
    controls.slider.radius = 2.0;
    controls.slider.thumb_size = 20.0;
    if let Some(selection) = selection {
        if let Some(size) = selection.checkbox_theme.icon_size {
            controls.checkbox.indicator_size = size.max(1.0);
        }
        if let Some(size) = selection.radio_theme.icon_size {
            controls.radio.indicator_size = size.max(1.0);
        }
        if let Some(size) = selection.switch_theme.minimum_size {
            controls.switch.width = size.width.max(1.0);
            controls.switch.height = size.height.max(1.0);
        }
        if let Some(size) = selection.switch_theme.thumb_size {
            controls.switch.thumb_size = size.max(1.0);
        }
        if let Some(height) = selection.slider_theme.track_height {
            controls.slider.track_height = height.max(1.0);
            controls.slider.radius = controls.slider.track_height * 0.5;
        }
        if let Some(size) = selection.slider_theme.thumb_size {
            controls.slider.thumb_size = size.max(1.0);
        }
    }
    controls
}

/// `_SliderDefaultsM3Year2023.thumbColor` and `disabledThumbColor`.
fn default_thumb_color(
    colors: &incular_controls::ControlColors,
    enabled: bool,
) -> incular_core::Color {
    if enabled {
        colors.accent
    } else {
        colors.disabled_foreground
    }
}

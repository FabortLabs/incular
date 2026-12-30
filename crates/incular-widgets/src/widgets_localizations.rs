//! Localized resources owned by the design-system-neutral widgets layer.

use std::{borrow::Cow, rc::Rc};

use incular_config::{Locale, LocaleResolver, LocalizationCatalog, TextDirection};

use crate::{BuildContext, Widget};

/// The widget-layer direction and standard labels for one locale.
///
/// A catalog can override individual resources by their Flutter names
/// (for example, `radioButtonUnselectedLabel`). Missing keys use the
/// default English resources, independent of any design system.
#[derive(Clone)]
pub struct WidgetsLocalizations {
    locale: Locale,
    catalog: Option<Rc<dyn LocalizationCatalog>>,
}

impl Default for WidgetsLocalizations {
    fn default() -> Self {
        Self {
            locale: "en-US".parse().expect("built-in widgets locale is valid"),
            catalog: None,
        }
    }
}

macro_rules! widget_labels {
    ($($method:ident => $key:literal : $english:literal),* $(,)?) => {
        $(
            #[doc = concat!("Returns the localized `", $key, "` resource.")]
            #[must_use]
            pub fn $method(&self) -> Cow<'_, str> {
                self.label($key, $english)
            }
        )*
    };
}

impl WidgetsLocalizations {
    /// Creates a widget resource set with a caller's preferred locale and
    /// optional override messages.
    #[must_use]
    pub fn new(locale: Locale, catalog: impl LocalizationCatalog + 'static) -> Self {
        Self::for_app(Some(locale), Some(Rc::new(catalog)))
    }

    pub(crate) fn for_app(
        locale: Option<Locale>,
        catalog: Option<Rc<dyn LocalizationCatalog>>,
    ) -> Self {
        Self {
            locale: locale.unwrap_or_else(|| Self::default().locale),
            catalog,
        }
    }

    /// Installs these resources for the subtree without changing its
    /// application-owned message catalog.
    #[must_use]
    pub fn wrap(self, child: impl Into<Widget>) -> Widget {
        Widget::environment_scope(self, child.into())
    }

    /// The closest installed widget resource set. Subscribes to replacements.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.depend_on::<Self>()
    }

    /// Retrieves the closest widget resource set, diagnosing its absence.
    pub fn of(context: &BuildContext<'_>) -> Result<Self, incular_core::FlutterError> {
        Self::maybe_of(context).ok_or_else(|| crate::tree::missing_widgets_localizations(context))
    }

    /// Reading direction for this locale, whether or not a catalog has
    /// messages in it. `WidgetsApp` gives its `Directionality` the same one.
    #[must_use]
    pub fn text_direction(&self) -> TextDirection {
        LocaleResolver::text_direction(&self.locale)
    }

    widget_labels!(
        reorder_item_to_start => "reorderItemToStart": "Move to the start",
        reorder_item_to_end => "reorderItemToEnd": "Move to the end",
        reorder_item_up => "reorderItemUp": "Move up",
        reorder_item_down => "reorderItemDown": "Move down",
        reorder_item_left => "reorderItemLeft": "Move left",
        reorder_item_right => "reorderItemRight": "Move right",
        search_results_found => "searchResultsFound": "Search results found",
        no_results_found => "noResultsFound": "No results found",
        copy_button_label => "copyButtonLabel": "Copy",
        cut_button_label => "cutButtonLabel": "Cut",
        paste_button_label => "pasteButtonLabel": "Paste",
        select_all_button_label => "selectAllButtonLabel": "Select all",
        look_up_button_label => "lookUpButtonLabel": "Look Up",
        search_web_button_label => "searchWebButtonLabel": "Search Web",
        share_button_label => "shareButtonLabel": "Share",
        radio_button_unselected_label => "radioButtonUnselectedLabel": "Not selected",
    );

    fn label(&self, key: &str, english: &'static str) -> Cow<'_, str> {
        Cow::Borrowed(self.message(key).unwrap_or(english))
    }

    /// The catalog's own message for `key`, if it has one.
    pub(crate) fn message(&self, key: &str) -> Option<&str> {
        LocaleResolver::resolve_message(
            std::slice::from_ref(&self.locale),
            self.catalog.as_deref()?,
            key,
        )
        .map(|message| message.value)
    }
}

/// The default US English widget resource set.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultWidgetsLocalizations;

impl DefaultWidgetsLocalizations {
    /// Returns the built-in resource set. Loading does not require I/O.
    #[must_use]
    pub fn load() -> WidgetsLocalizations {
        WidgetsLocalizations::default()
    }
}

//! What a field's configuration asks of the iOS keyboard, as Flutter's
//! `FlutterTextInputPlugin` maps it.

use incular_config::Brightness;
use incular_platform::{
    SmartDashesType, SmartQuotesType, TextCapitalization, TextInputAction, TextInputConfiguration,
    TextInputType,
};
use objc2_foundation::NSString;
use objc2_ui_kit::{
    UIKeyboardAppearance, UIKeyboardType, UIReturnKeyType, UITextAutocapitalizationType,
    UITextAutocorrectionType, UITextContentType, UITextInlinePredictionType, UITextSmartDashesType,
    UITextSmartQuotesType, UITextSpellCheckingType,
};

pub(super) const fn keyboard_type(input: TextInputType) -> UIKeyboardType {
    match input {
        TextInputType::DateTime
        | TextInputType::Number { signed: true, .. }
        | TextInputType::NumberPassword { signed: true, .. } => {
            UIKeyboardType::NumbersAndPunctuation
        }
        TextInputType::Number { decimal: true, .. }
        | TextInputType::NumberPassword { decimal: true, .. } => UIKeyboardType::DecimalPad,
        TextInputType::Number { .. } | TextInputType::NumberPassword { .. } => {
            UIKeyboardType::NumberPad
        }
        TextInputType::Phone => UIKeyboardType::PhonePad,
        TextInputType::Email => UIKeyboardType::EmailAddress,
        TextInputType::Url => UIKeyboardType::URL,
        TextInputType::Password => UIKeyboardType::ASCIICapable,
        TextInputType::Name => UIKeyboardType::NamePhonePad,
        TextInputType::WebSearch => UIKeyboardType::WebSearch,
        TextInputType::Twitter => UIKeyboardType::Twitter,
        TextInputType::Text
        | TextInputType::Multiline
        | TextInputType::StreetAddress
        | TextInputType::None => UIKeyboardType::Default,
    }
}

pub(super) const fn return_key(action: TextInputAction) -> UIReturnKeyType {
    match action {
        TextInputAction::Done => UIReturnKeyType::Done,
        TextInputAction::Go => UIReturnKeyType::Go,
        TextInputAction::Send => UIReturnKeyType::Send,
        TextInputAction::Search => UIReturnKeyType::Search,
        TextInputAction::Next => UIReturnKeyType::Next,
        TextInputAction::ContinueAction => UIReturnKeyType::Continue,
        TextInputAction::Join => UIReturnKeyType::Join,
        TextInputAction::Route => UIReturnKeyType::Route,
        TextInputAction::EmergencyCall => UIReturnKeyType::EmergencyCall,
        TextInputAction::Unspecified
        | TextInputAction::None
        | TextInputAction::Previous
        | TextInputAction::Newline => UIReturnKeyType::Default,
    }
}

pub(super) const fn capitalization(value: TextCapitalization) -> UITextAutocapitalizationType {
    match value {
        TextCapitalization::Characters => UITextAutocapitalizationType::AllCharacters,
        TextCapitalization::Sentences => UITextAutocapitalizationType::Sentences,
        TextCapitalization::Words => UITextAutocapitalizationType::Words,
        TextCapitalization::None => UITextAutocapitalizationType::None,
    }
}

pub(super) const fn autocorrection(enabled: bool) -> UITextAutocorrectionType {
    if enabled {
        UITextAutocorrectionType::Default
    } else {
        UITextAutocorrectionType::No
    }
}

pub(super) const fn spell_checking(enabled: bool) -> UITextSpellCheckingType {
    if enabled {
        UITextSpellCheckingType::Default
    } else {
        UITextSpellCheckingType::No
    }
}

pub(super) const fn smart_dashes(value: SmartDashesType) -> UITextSmartDashesType {
    match value {
        SmartDashesType::Disabled => UITextSmartDashesType::No,
        SmartDashesType::Enabled => UITextSmartDashesType::Yes,
    }
}

pub(super) const fn smart_quotes(value: SmartQuotesType) -> UITextSmartQuotesType {
    match value {
        SmartQuotesType::Disabled => UITextSmartQuotesType::No,
        SmartQuotesType::Enabled => UITextSmartQuotesType::Yes,
    }
}

/// Inline prediction stays off unless the field asks for it.
pub(super) const fn inline_prediction(value: Option<bool>) -> UITextInlinePredictionType {
    match value {
        Some(true) => UITextInlinePredictionType::Yes,
        _ => UITextInlinePredictionType::No,
    }
}

pub(super) const fn appearance(brightness: Brightness) -> UIKeyboardAppearance {
    match brightness {
        Brightness::Dark => UIKeyboardAppearance::Dark,
        Brightness::Light => UIKeyboardAppearance::Light,
    }
}

/// Whether password managers should take part, which needs the view to pass
/// for a `UITextField`.
pub(super) fn is_password(configuration: &TextInputConfiguration) -> bool {
    configuration.obscure_text
        || configuration
            .traits
            .autofill_hints
            .as_deref()
            .and_then(<[String]>::first)
            .is_some_and(|hint| matches!(hint.as_str(), "password" | "username" | "newPassword"))
}

/// The content type of a field's first autofill hint. iOS takes a hint it
/// does not know as the type's own name.
pub(super) fn with_content_type<R>(hint: &str, f: impl FnOnce(&UITextContentType) -> R) -> R {
    use objc2_ui_kit::*;
    // SAFETY: these are UIKit's constant strings, available since iOS 10 to 12.
    let known = unsafe {
        match hint {
            "addressCityAndState" => UITextContentTypeAddressCityAndState,
            "addressState" => UITextContentTypeAddressState,
            "addressCity" => UITextContentTypeAddressCity,
            "sublocality" => UITextContentTypeSublocality,
            "streetAddressLine1" => UITextContentTypeStreetAddressLine1,
            "streetAddressLine2" => UITextContentTypeStreetAddressLine2,
            "countryName" => UITextContentTypeCountryName,
            "fullStreetAddress" => UITextContentTypeFullStreetAddress,
            "postalCode" => UITextContentTypePostalCode,
            "location" => UITextContentTypeLocation,
            "creditCardNumber" => UITextContentTypeCreditCardNumber,
            "email" => UITextContentTypeEmailAddress,
            "jobTitle" => UITextContentTypeJobTitle,
            "givenName" => UITextContentTypeGivenName,
            "middleName" => UITextContentTypeMiddleName,
            "familyName" => UITextContentTypeFamilyName,
            "name" => UITextContentTypeName,
            "namePrefix" => UITextContentTypeNamePrefix,
            "nameSuffix" => UITextContentTypeNameSuffix,
            "nickname" => UITextContentTypeNickname,
            "organizationName" => UITextContentTypeOrganizationName,
            "telephoneNumber" => UITextContentTypeTelephoneNumber,
            "password" => UITextContentTypePassword,
            "oneTimeCode" => UITextContentTypeOneTimeCode,
            "newPassword" => UITextContentTypeNewPassword,
            other => return f(&NSString::from_str(other)),
        }
    };
    f(known)
}

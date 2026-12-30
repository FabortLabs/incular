use crate::system::media_foundation::media_foundation;
use windows::Win32::Foundation::ERROR_MOD_NOT_FOUND;

/// Its functions are found by name while the app runs, so only this tells
/// whether the names and their types are right.
#[test]
fn media_foundation_loads_or_says_that_it_is_missing() {
    let media = match media_foundation() {
        Ok(media) => media,
        Err(error) => return assert_eq!(error.code(), ERROR_MOD_NOT_FOUND.to_hresult()),
    };
    let attributes = media.attributes(|_| Ok(())).unwrap();
    assert!(media.media_type().is_ok());
    // They do not say which devices are meant.
    assert!(media.device_sources(&attributes).is_err());
    assert!(media.device_source(&attributes).is_err());
}

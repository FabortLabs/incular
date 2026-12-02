use incular::core::RestorationKey;
use incular::prelude::{RestorableInt, RestorableValueAccessError, RestorationPropertyRegistry};

#[test]
fn facade_checks_registration_and_disposal_of_real_restoration_values() {
    let id = RestorationKey::new("document-id").unwrap();
    let value = RestorableInt::detached(id.clone(), 7);
    assert_eq!(value.get(), 7);
    assert_eq!(
        value.get_registered(),
        Err(RestorableValueAccessError::Unregistered)
    );
    let owner = RestorationPropertyRegistry::detached();
    owner.register(&value, id, 9).unwrap();
    assert_eq!(value.get_registered(), Ok(9));
    value.dispose().unwrap();
    assert_eq!(
        value.get_registered(),
        Err(RestorableValueAccessError::Disposed)
    );
}

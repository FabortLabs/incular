//! Only a feed signed by one of the app's keys opens.

use incular_package::{Artifact, Digest, Feed, FeedError, PackageFormat, Release, SigningKey};

const APP: &str = "com.example.notes";

fn key() -> SigningKey {
    SigningKey::parse(&SigningKey::generate()).unwrap()
}

fn feed() -> Feed {
    let artifact = Artifact {
        url: "notes.AppImage".into(),
        size: 3,
        sha256: "00".repeat(32),
    };
    Feed {
        app: APP.into(),
        signed_at: 1,
        releases: vec![Release {
            version: "1.1".into(),
            build: 1,
            notes: "Faster “search”.\n".into(),
            files: [(
                incular_package::artifact_key("x86_64", PackageFormat::AppImage),
                artifact,
            )]
            .into(),
        }],
    }
}

fn open(text: &str, key: &SigningKey) -> Result<Feed, FeedError> {
    Feed::open(text.as_bytes(), APP, &[key.public_key()])
}

#[test]
fn a_signed_feed_opens_with_either_key_of_a_change() {
    let (first, second) = (key(), key());
    let (first_public, second_public) = (first.public_key(), second.public_key());
    let both = feed().sign(&[first, second]);
    for public in [first_public, second_public] {
        assert_eq!(
            Feed::open(both.as_bytes(), APP, &[key().public_key(), public]).unwrap(),
            feed()
        );
    }
}

#[test]
fn nothing_else_opens() {
    let key = key();
    let text = feed().sign(std::slice::from_ref(&key));
    let changed = text.replace("notes.AppImage", "other.AppImage");
    assert_ne!(changed, text);
    assert!(matches!(open(&changed, &key), Err(FeedError::Signature)));
    let bare =
        serde_json::json!({"signed": serde_json::to_string(&feed()).unwrap(), "signatures": []});
    assert!(matches!(
        open(&bare.to_string(), &key),
        Err(FeedError::Signature)
    ));
    assert!(matches!(open("{}", &key), Err(FeedError::Format(_))));
    assert!(matches!(
        Feed::open(text.as_bytes(), "com.example.other", &[key.public_key()]),
        Err(FeedError::OtherApp { .. })
    ));
    assert!(matches!(
        Feed::open(text.as_bytes(), APP, &[]),
        Err(FeedError::Signature)
    ));
    assert!(matches!(
        Feed::open(text.as_bytes(), APP, &["short".into()]),
        Err(FeedError::PublicKey(_))
    ));
}

#[test]
fn keys_and_digests_are_text() {
    let text = SigningKey::generate();
    let key = SigningKey::parse(&format!("{text}\n")).unwrap();
    assert_eq!(key.public_key().len(), 44);
    assert!(!format!("{key:?}").contains(&text));
    assert!(SigningKey::parse("bm90IGEga2V5").is_err());
    let mut digest = Digest::new();
    digest.update(b"a");
    digest.update(b"bc");
    assert_eq!(
        digest.finish(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

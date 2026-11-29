use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_image::{
    ImageChunkEvent, ImageError, ImageSource, MAX_NETWORK_IMAGE_ENCODED_BYTES,
    NetworkImageHttpClient, NetworkImageRequest, NetworkImageResponse,
};

const URL: &str = "https://images.example.invalid/transparent.png";
const PNG: &[u8] = include_bytes!("fixtures/network_progress_transparent.png");

struct OneResponse {
    calls: AtomicUsize,
    response: Mutex<Option<Result<NetworkImageResponse, ImageError>>>,
}

impl OneResponse {
    fn new(response: Result<NetworkImageResponse, ImageError>) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            response: Mutex::new(Some(response)),
        }
    }
}

impl NetworkImageHttpClient for OneResponse {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        assert_eq!(request.uri(), URL);
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.response
            .lock()
            .unwrap()
            .take()
            .expect("unexpected repeat request")
    }
}

#[test]
fn non_200_drains_all_packets_before_the_typed_status_and_never_reports_progress() {
    let reads = Arc::new(AtomicUsize::new(0));
    let body = (0..4).map({
        let reads = reads.clone();
        move |i| {
            reads.fetch_add(1, Ordering::Relaxed);
            Ok(vec![i; 8])
        }
    });
    let client = OneResponse::new(Ok(NetworkImageResponse::new(404, Some(32), body)));
    let result = NetworkImageRequest::new(URL)
        .load(&client, |_| panic!("an error body is not image progress"));
    assert_eq!(reads.load(Ordering::Relaxed), 4);
    assert_eq!(client.calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        result.unwrap_err(),
        ImageError::NetworkStatus {
            status: 404,
            uri: URL.into()
        }
    );
}

#[test]
fn successful_response_reports_each_real_packet_then_decodes_with_source_and_scale() {
    for expected in [None, Some(PNG.len() as u64)] {
        let body = PNG.chunks(8).map(|chunk| Ok(chunk.to_vec()));
        let client = OneResponse::new(Ok(NetworkImageResponse::new(200, expected, body)));
        let mut events = Vec::new();
        let image = NetworkImageRequest::new(URL)
            .with_scale(2.)
            .load(&client, |event| events.push(event))
            .unwrap();
        let total = PNG.len() as u64;
        assert_eq!(
            events,
            (1..=total.div_ceil(8))
                .map(|i| ImageChunkEvent::new((i * 8).min(total), expected))
                .collect::<Vec<_>>()
        );
        assert_eq!(image.source(), &ImageSource::Network(URL.into()));
        assert_eq!(image.scale(), 2.);
        assert_eq!(image.decoded().pixels().as_ref(), &[0, 0, 0, 0]);
    }
}

#[test]
fn transport_failure_and_empty_success_do_not_masquerade_as_decode_failures() {
    let request = NetworkImageRequest::new(URL);
    let transport_error = ImageError::Io("connection closed".into());
    let client = OneResponse::new(Err(transport_error.clone()));
    assert_eq!(
        request.load(&client, |_| unreachable!()).unwrap_err(),
        transport_error
    );

    let client = OneResponse::new(Ok(NetworkImageResponse::new(
        200,
        Some(0),
        std::iter::empty(),
    )));
    assert_eq!(
        request.load(&client, |_| unreachable!()).unwrap_err(),
        ImageError::EmptyNetworkImage { uri: URL.into() }
    );
}

#[test]
fn oversized_declared_success_does_not_read_or_allocate_the_body() {
    let body = std::iter::from_fn(|| panic!("oversized body must not be read"));
    let client = OneResponse::new(Ok(NetworkImageResponse::new(
        200,
        Some(MAX_NETWORK_IMAGE_ENCODED_BYTES + 1),
        body,
    )));
    assert_eq!(
        NetworkImageRequest::new(URL)
            .load(&client, |_| unreachable!())
            .unwrap_err(),
        ImageError::NetworkBodyTooLarge {
            limit: MAX_NETWORK_IMAGE_ENCODED_BYTES
        }
    );
}

#[test]
fn request_identity_respects_values_and_omits_header_secrets_from_debug_output() {
    let request = NetworkImageRequest::new(URL);
    let headers = BTreeMap::from([
        ("Authorization".into(), "test-private-value".into()),
        ("Accept".into(), "image/png".into()),
    ]);
    let tagged = request.clone().with_headers(headers.clone());
    assert_eq!(tagged.headers(), Some(&headers));
    assert_ne!(request, tagged);
    assert_ne!(request, request.clone().with_headers(BTreeMap::new()));
    assert_eq!(tagged, request.clone().with_headers(headers));
    assert_ne!(tagged, tagged.clone().with_scale(2.));
    assert!(!format!("{tagged:?}").contains("test-private-value"));
}

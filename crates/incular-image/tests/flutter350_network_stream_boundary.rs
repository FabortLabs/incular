//! Native delivery for a manually supplied response, not an HTTP transport.

use std::{cell::RefCell, rc::Rc};

use incular_image::{
    ImageChunkEvent, ImageError, ImageLoadState, ImageProvider, ImageStream, ImageStreamListener,
    MemoryImage,
};

const TRANSPARENT: &[u8] = include_bytes!("fixtures/network_progress_transparent.png");

#[test]
fn every_original_eight_byte_chunk_arrives_before_the_decoded_png_frame() {
    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Chunk(ImageChunkEvent),
        Frame {
            width: u32,
            height: u32,
            pixels: Vec<u8>,
            synchronous: bool,
        },
    }

    let (stream, complete) = ImageStream::loading();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let _listener = stream.listen(
        ImageStreamListener::new(Rc::new({
            let observed = observed.clone();
            move |info, synchronous| {
                let image = info.image().decoded();
                observed.borrow_mut().push(Event::Frame {
                    width: image.width(),
                    height: image.height(),
                    pixels: image.pixels().to_vec(),
                    synchronous,
                });
            }
        }))
        .on_chunk(Rc::new({
            let observed = observed.clone();
            move |event| observed.borrow_mut().push(Event::Chunk(event))
        }))
        .on_error(Rc::new(|error, _| panic!("PNG rejected: {error}"))),
    );
    let total = TRANSPARENT.len() as u64;
    let mut bytes = Vec::new();
    for packet in TRANSPARENT.chunks(8) {
        bytes.extend_from_slice(packet);
        assert!(complete.report_chunk(ImageChunkEvent::new(bytes.len() as u64, Some(total))));
        assert!(matches!(stream.state(), ImageLoadState::Loading(_)));
    }
    assert!(complete.complete(MemoryImage::new(bytes).load().unwrap()));
    let mut expected = (1..=total.div_ceil(8))
        .map(|i| Event::Chunk(ImageChunkEvent::new((8 * i).min(total), Some(total))))
        .collect::<Vec<_>>();
    expected.push(Event::Frame {
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 0],
        synchronous: false,
    });
    assert_eq!(*observed.borrow(), expected);
}

#[test]
fn a_typed_io_failure_arrives_at_the_active_listener_and_not_the_fallback_reporter() {
    let (stream, complete) = ImageStream::loading();
    complete.set_unhandled_error_reporter(|error, _| panic!("error escaped its listener: {error}"));
    let errors = Rc::new(RefCell::new(Vec::new()));
    let _listener = stream.listen(
        ImageStreamListener::new(Rc::new(|_, _| panic!("not an image"))).on_error(Rc::new({
            let errors = errors.clone();
            move |error, _| errors.borrow_mut().push(error)
        })),
    );
    let error = ImageError::Io("response transport closed".to_owned());
    assert!(complete.fail(error.clone()));
    assert_eq!(errors.borrow().as_slice(), std::slice::from_ref(&error));
    assert_eq!(stream.state(), ImageLoadState::Failed(error));
    assert!(!complete.report_chunk(ImageChunkEvent::new(8, None)));
}

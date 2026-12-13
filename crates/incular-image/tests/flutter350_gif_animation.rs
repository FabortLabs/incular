use std::{sync::Arc, time::Duration};

use incular_image::AnimatedGifDecoder;

const GIF: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_animated_1x1.gif"
);

#[test]
fn flutter_fixture_decodes_three_colors_at_exact_delays_then_loops() {
    let mut decoder = AnimatedGifDecoder::from_bytes(Arc::from(GIF)).unwrap();
    assert_eq!(decoder.frame_count().get(), 3);
    assert_eq!(decoder.repetition_count(), None);
    for expected in [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 0, 0, 255],
    ] {
        let frame = decoder.decode_next().unwrap();
        assert_eq!(frame.duration, Duration::from_millis(100));
        assert_eq!(
            (
                frame.image.image().decoded().width(),
                frame.image.image().decoded().height()
            ),
            (1, 1)
        );
        assert_eq!(frame.image.image().decoded().pixels().as_ref(), expected);
    }
}

#[test]
fn partial_frames_keep_clear_and_restore_only_their_own_regions() {
    use gif::{DisposalMethod, Encoder, Frame, Repeat};
    use std::borrow::Cow;

    let mut bytes = Vec::new();
    {
        let palette = &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut encoder = Encoder::new(&mut bytes, 2, 1, palette).unwrap();
        encoder.set_repeat(Repeat::Finite(2)).unwrap();
        for (left, indexes, dispose) in [
            (0, &b"\x01\x01"[..], DisposalMethod::Keep),
            (1, &b"\x02"[..], DisposalMethod::Previous),
            (0, &b"\x03\x00"[..], DisposalMethod::Background),
            (1, &b"\x02"[..], DisposalMethod::Keep),
        ] {
            encoder
                .write_frame(&Frame {
                    left,
                    width: indexes.len() as u16,
                    height: 1,
                    dispose,
                    transparent: Some(0),
                    buffer: Cow::Borrowed(indexes),
                    ..Frame::default()
                })
                .unwrap();
        }
    }
    let mut decoder = AnimatedGifDecoder::from_bytes(Arc::from(bytes)).unwrap();
    assert_eq!(decoder.frame_count().get(), 4);
    assert_eq!(decoder.repetition_count(), Some(2));
    let red = [255, 0, 0, 255];
    let green = [0, 255, 0, 255];
    let blue = [0, 0, 255, 255];
    for expected in [
        [red, red],
        [red, green],
        [blue, red],
        [[0; 4], green],
        [red, red],
    ] {
        assert_eq!(
            decoder
                .decode_next()
                .unwrap()
                .image
                .image()
                .decoded()
                .pixels()
                .as_ref(),
            expected.concat()
        );
    }
}

use crate::resample::Resampler;

fn resampled(from: f64, to: f64, channels: u16, samples: &[f32], piece: usize) -> Vec<f32> {
    let mut resampler = Resampler::new(from, to, channels);
    let pieces = samples.chunks(piece);
    pieces.flat_map(|piece| resampler.push(piece)).collect()
}

#[test]
fn pieces_change_nothing() {
    let ramp: Vec<f32> = (0..4_800).map(|index| index as f32).collect();
    for (from, to) in [(44_100., 48_000.), (48_000., 16_000.), (48_000., 44_100.)] {
        let whole = resampled(from, to, 1, &ramp, ramp.len());
        let pieces = resampled(from, to, 1, &ramp, 128);
        assert_eq!(pieces.len(), whole.len());
        let steps = whole.windows(2).map(|pair| f64::from(pair[1] - pair[0]));
        for ((piece, whole), step) in pieces.iter().zip(&whole).zip(steps) {
            assert!((piece - whole).abs() < 0.01, "{piece} is not {whole}");
            assert!((step - from / to).abs() < 0.1, "a step of {step}");
        }
        let wanted = 4_800. * to / from;
        assert!((whole.len() as f64 - wanted).abs() < 6., "{}", whole.len());
    }
}

#[test]
fn a_third_of_the_rate_averages_three() {
    let samples = [0., 3., 6., 1., 1., 1., 9., 9., 9., 0., 0., 0.];
    assert_eq!(
        resampled(48_000., 16_000., 1, &samples, 12)[..3],
        [3., 1., 9.]
    );
}

#[test]
fn channels_stay_apart() {
    let samples: Vec<f32> = [1., -1.].repeat(1_000);
    let out = resampled(44_100., 48_000., 2, &samples, 256);
    assert!(
        out.as_chunks::<2>()
            .0
            .iter()
            .all(|frame| *frame == [1., -1.])
    );
}

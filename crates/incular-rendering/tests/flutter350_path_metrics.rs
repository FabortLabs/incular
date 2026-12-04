use incular_core::{Offset, Rect, Size};
use incular_rendering::{Path, PathMetric, PathTangent};

fn at(x: f32, y: f32) -> Offset {
    Offset::new(x, y)
}
fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.000_15,
        "{actual} vs {expected}"
    );
}

fn verify_tangent(metric: &PathMetric, distance: f32, expected: [f32; 4]) {
    let tangent = metric.tangent_for_offset(distance).unwrap();
    for (actual, expected) in [
        tangent.position.x,
        tangent.position.y,
        tangent.vector.x,
        tangent.vector.y,
    ]
    .into_iter()
    .zip(expected)
    {
        near(actual, expected);
    }
}

#[test]
fn metric_snapshot_skips_zero_length_contours_and_clamps_queries() {
    let mut b = Path::builder();
    b.move_to(at(5., 5.))
        .move_to(at(10., 10.))
        .line_to(at(20., 10.))
        .line_to(at(20., 30.))
        .move_to(at(80., 80.))
        .line_to(at(80., 80.))
        .close()
        .move_to(at(100., 95.))
        .line_to(at(104., 98.))
        .close()
        .move_to(at(500., 500.));
    let path = b.build();
    let mut metrics = path.compute_metrics(false);
    let first = metrics.next().unwrap();
    let last = metrics.next().unwrap();
    assert!(metrics.next().is_none());
    assert_eq!(
        (first.contour_index(), first.is_closed(), first.length()),
        (0, false, 30.)
    );
    assert_eq!(
        (last.contour_index(), last.is_closed(), last.length()),
        (1, true, 10.)
    );
    verify_tangent(&first, f32::NEG_INFINITY, [10., 10., 1., 0.]);
    verify_tangent(&first, 10., [20., 10., 1., 0.]);
    verify_tangent(&first, 15., [20., 15., 0., 1.]);
    verify_tangent(&first, f32::INFINITY, [20., 30., 0., 1.]);
    assert_eq!(first.tangent_for_offset(f32::NAN), None);
    verify_tangent(&last, 10., [100., 95., -0.8, -0.6]);
    near(
        first.tangent_for_offset(15.).unwrap().angle(),
        -std::f32::consts::FRAC_PI_2,
    );

    let closed = path.compute_metrics(true).next().unwrap();
    assert!(closed.is_closed());
    near(closed.length(), 52.360_68);
    verify_tangent(
        &closed,
        closed.length(),
        [10., 10., -0.447_213_6, -0.894_427_2],
    );
    assert!(!path.compute_metrics(false).next().unwrap().is_closed());
}

#[test]
fn sampled_curves_measure_the_source_verbs_instead_of_the_gpu_approximation() {
    for (kind, length, sample) in [
        (
            0,
            123.608_51,
            [58.220_043, 56.837_704, 0.978_845_06, 0.204_603_03],
        ),
        (
            1,
            155.013_35,
            [81.015_56, 20.372_833, 0.728_696_5, 0.684_836_75],
        ),
        (
            2,
            110.158_94,
            [58.636_623, 43.252_075, 0.991_812_8, 0.127_700_06],
        ),
        (
            3,
            48.317_29,
            [83.993_256, 66.002_525, -0.936_379_85, 0.350_988_27],
        ),
    ] {
        let mut b = Path::builder();
        if kind == 3 {
            b.arc_to(
                Rect::from_origin_size(at(20., 30.), Size::new(80., 40.)),
                0.,
                std::f32::consts::FRAC_PI_2,
                false,
            );
        } else {
            b.move_to(at(10., 20.));
            match kind {
                0 => {
                    b.quadratic_to(at(65., 90.), at(110., 30.));
                }
                1 => {
                    b.cubic_to(at(10., 20.), at(86., -38.), at(113., 90.));
                }
                _ => {
                    b.conic_to(at(65., 90.), at(110., 30.), 0.4);
                }
            }
        }
        let metric = b.build().compute_metrics(false).next().unwrap();
        near(metric.length(), length);
        verify_tangent(&metric, metric.length() * 0.5, sample);
        if kind == 1 {
            verify_tangent(&metric, 0., [10., 20., 0.794_951_26, -0.606_673_3]);
        }
    }
}

#[test]
fn a_metric_outlives_its_original_path_value() {
    let mut b = Path::builder();
    b.move_to(at(5., 10.)).line_to(at(8., 14.));
    let metric: PathMetric = b.build().compute_metrics(false).next().unwrap();
    assert_eq!(metric.length(), 5.);
    assert_eq!(
        metric.tangent_for_offset(0.),
        Some(PathTangent {
            position: at(5., 10.),
            vector: at(0.6, 0.8)
        })
    );
}

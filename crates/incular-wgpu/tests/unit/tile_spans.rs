use super::*;

#[test]
fn sparse_sweep_matches_scalar_winding_at_every_pixel() {
    let bounds = [2, 3, 150, 100];
    let mut edges = Vec::new();
    let mut add = |[x, y, r, b]: [i32; 4], reverse| {
        if reverse {
            edges.extend([(x, y, b), (r, b, y)]);
        } else {
            edges.extend([(x, b, y), (r, y, b)]);
        }
    };
    for i in 0..10 {
        add([i * 12 - 2, 5, i * 12 + 2, 19], false);
    }
    add([10, 8, 13, 12], true);
    add([22, 6, 28, 14], false);
    add([49, 7, 51, 11], false);
    add([49, 7, 51, 11], true);
    add([148, 90, 156, 98], false);
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let spans = sweep(bounds, &edges, rule).unwrap();
        for y in bounds[1]..bounds[3] {
            for x in bounds[0]..bounds[2] {
                let expected = edges
                    .iter()
                    .filter(|&&(xx, a, b)| xx <= x && a.min(b) <= y && y < a.max(b))
                    .map(|&(_, a, b)| if a < b { 1 } else { -1 })
                    .sum::<i32>();
                let hits = spans
                    .iter()
                    .filter(|&&[l, t, r, b]| l <= x && x < r && t <= y && y < b)
                    .count();
                assert_eq!(
                    hits,
                    usize::from(filled(expected, rule)),
                    "{rule:?} {x},{y}"
                );
            }
        }
    }
}

#[test]
fn dense_and_complex_fills_keep_original_path() {
    assert!(
        sweep(
            [0, 0, 100, 100],
            &[(0, 0, 100), (100, 100, 0)],
            FillRule::NonZero
        )
        .is_none()
    );
    let too_many = vec![(0, 1, 2); MAX_EDGES + 1];
    assert!(sweep([0, 0, 100, 100], &too_many, FillRule::NonZero).is_none());
}

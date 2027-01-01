//! Pages on paper.

use crate::layout::{Size, chosen_pages, place};

/// Portrait A4 in 96ths of an inch.
const A4: Size = Size {
    width: 793.7,
    height: 1122.5,
};
const A4_LANDSCAPE: Size = Size {
    width: A4.height,
    height: A4.width,
};

fn to_paper([m11, m12, m21, m22, dx, dy]: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (x * m11 + y * m21 + dx, x * m12 + y * m22 + dy)
}

#[track_caller]
fn assert_near(point: (f32, f32), expected: (f32, f32)) {
    assert!(
        (point.0 - expected.0).abs() < 0.01 && (point.1 - expected.1).abs() < 0.01,
        "{point:?} is not {expected:?}"
    );
}

#[test]
fn a_page_of_the_papers_size_is_not_touched() {
    assert_eq!(place(A4, A4), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn a_small_page_keeps_its_size_in_the_middle() {
    let label = Size {
        width: 100.0,
        height: 200.0,
    };
    let matrix = place(label, A4);
    assert_near(
        to_paper(matrix, 50.0, 100.0),
        (A4.width / 2.0, A4.height / 2.0),
    );
    assert_eq!((matrix[0], matrix[3]), (1.0, 1.0));
}

#[test]
fn a_large_page_shrinks_to_the_paper() {
    let poster = Size {
        width: A4.width * 2.0,
        height: A4.height * 2.0,
    };
    let matrix = place(poster, A4);
    assert_near(to_paper(matrix, 0.0, 0.0), (0.0, 0.0));
    assert_near(
        to_paper(matrix, poster.width, poster.height),
        (A4.width, A4.height),
    );
}

#[test]
fn a_page_that_lies_the_other_way_is_turned() {
    for (page, paper) in [(A4_LANDSCAPE, A4), (A4, A4_LANDSCAPE)] {
        let matrix = place(page, paper);
        // Clockwise: the top left corner goes to the top right.
        assert_near(to_paper(matrix, 0.0, 0.0), (paper.width, 0.0));
        assert_near(
            to_paper(matrix, page.width, 0.0),
            (paper.width, paper.height),
        );
        assert_near(
            to_paper(matrix, page.width, page.height),
            (0.0, paper.height),
        );
    }
}

#[test]
fn ranges_choose_pages_in_their_order() {
    assert_eq!(chosen_pages(&[], 3), [0, 1, 2]);
    assert_eq!(chosen_pages(&[(5, 6), (1, 2)], 6), [4, 5, 0, 1]);
    // Outside the document.
    assert_eq!(chosen_pages(&[(0, 1), (3, 9)], 3), [0, 2]);
    assert!(chosen_pages(&[(7, 9)], 3).is_empty());
}

use incular_config::Constraints;
use incular_layout::{Table, TableColumnWidth, table_column_widths};

#[test]
fn composite_flex_is_independent_of_which_operand_has_intrinsic_width() {
    use TableColumnWidth::{Fixed, Flex};
    for (a, b) in [(Fixed(100.), Flex(1.)), (Flex(1.), Fixed(100.))] {
        assert_eq!(
            TableColumnWidth::minimum(a.clone(), b.clone()).flex_factor(),
            Some(1.)
        );
        assert_eq!(TableColumnWidth::maximum(a, b).flex_factor(), Some(1.));
    }
}

#[test]
fn combined_column_widths_keep_intrinsic_floors_under_flex_and_shrink() {
    use TableColumnWidth::{Fixed, Flex};
    let max = TableColumnWidth::maximum;
    let min = TableColumnWidth::minimum;
    for (width, policy, expected) in [
        (250., max(Fixed(100.), Flex(1.)), [125., 125.]),
        (160., max(Fixed(100.), Flex(1.)), [100., 60.]),
        (300., min(Fixed(100.), Flex(1.)), [150., 150.]),
        (300., min(Flex(2.), Flex(4.)), [200., 100.]),
        (300., max(Flex(2.), Flex(4.)), [240., 60.]),
    ] {
        let mut table = Table::new(2);
        table.column_widths = vec![(0, policy.clone())];
        let actual = table_column_widths(Constraints::new(width, width, 0., 600.), &[], &table);
        assert_eq!(actual.len(), 2);
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1e-4,
                "{width} {policy:?}: {actual} != {expected}"
            );
        }
    }
}

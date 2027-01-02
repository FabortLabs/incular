use super::*;

#[test]
fn hour_template_reads_actual_hour_fields_and_ignores_quoted_literals() {
    for pattern in ["HH:mm", "k", "HH 'at' mm", "HH''mm"] {
        assert_eq!(clock_pattern(pattern), Some(true), "{pattern}");
    }
    for pattern in ["h:mm a", "K a", "hh 'HH' a"] {
        assert_eq!(clock_pattern(pattern), Some(false), "{pattern}");
    }
    for pattern in ["'HH'", "mm", "HH h", "HH 'bad"] {
        assert_eq!(clock_pattern(pattern), None, "{pattern}");
    }
}

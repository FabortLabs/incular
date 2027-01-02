//! Every codec reads through `EncodedReader`. It must behave like a cursor
//! over the header and the data in one piece.

use std::io::{BufRead, Cursor, Read, Seek, SeekFrom};

#[path = "../src/encoded_reader.rs"]
mod reader;

use reader::EncodedReader;

fn check(header: &[u8], data: &[u8], seed: u32) {
    let whole = [header, data].concat();
    let mut expected = Cursor::new(whole.as_slice());
    let mut actual = if header.is_empty() {
        EncodedReader::new(data)
    } else {
        EncodedReader::with_header(header, data)
    };
    let mut state = seed;
    let mut random = |limit: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % limit
    };
    for step in 0..400 {
        let length = random(9) as usize;
        let context = format!("{}+{} bytes, step {step}", header.len(), data.len());
        match random(5) {
            0 => {
                let (mut a, mut b) = (vec![0; length], vec![0; length]);
                let count = actual.read(&mut a).unwrap();
                // A read may stop where the header ends.
                expected.read_exact(&mut b[..count]).unwrap();
                assert_eq!(a, b, "{context}");
                let ended = expected.fill_buf().unwrap().is_empty();
                assert!(count > 0 || length == 0 || ended, "{context}");
            }
            1 => {
                let (mut a, mut b) = (vec![0; length], vec![0; length]);
                let (got, want) = (actual.read_exact(&mut a), expected.read_exact(&mut b));
                let failed = want.is_err();
                assert_eq!(
                    got.map_err(|error| error.to_string()),
                    want.map_err(|error| error.to_string()),
                    "{context}"
                );
                if failed {
                    // What a failed read leaves in the buffer and where it
                    // leaves the reader are not specified.
                    actual.rewind().unwrap();
                    expected.rewind().unwrap();
                } else {
                    assert_eq!(a, b, "{context}");
                }
            }
            2 => {
                let got = actual.fill_buf().unwrap();
                let want = expected.fill_buf().unwrap();
                assert_eq!(got, &want[..got.len()], "{context}");
                assert_eq!(got.is_empty(), want.is_empty(), "{context}");
                let amount = length.min(got.len());
                actual.consume(amount);
                expected.consume(amount);
            }
            _ => {
                let offset = i64::from(random(60)) - 30;
                let from = match random(3) {
                    0 => SeekFrom::Start(offset.unsigned_abs()),
                    1 => SeekFrom::End(offset),
                    _ => SeekFrom::Current(offset),
                };
                match (actual.seek(from), expected.seek(from)) {
                    (Ok(got), Ok(want)) => assert_eq!(got, want, "{context}"),
                    (got, want) => assert_eq!(got.is_err(), want.is_err(), "{context}"),
                }
            }
        }
        assert_eq!(
            actual.stream_position().unwrap(),
            expected.stream_position().unwrap(),
            "{context}"
        );
    }
}

#[test]
fn the_header_and_the_data_read_like_one_buffer() {
    let bytes: Vec<u8> = (1..=60).collect();
    for header in [0, 1, 12, 30] {
        for data in [0, 1, 7, 30] {
            for seed in 1..20 {
                check(&bytes[..header], &bytes[30..30 + data], seed);
            }
        }
    }
}

use crate::{
    AudioCodec, AudioFormat,
    sound::{Sound, opus_head, with_adts},
};
use incular_platform::device::DeviceError;
use proptest::prelude::*;

/// How an ADTS file of `ffmpeg` starts: 44100 samples a second, two channels.
const ADTS: [u8; 7] = [0xff, 0xf1, 0x50, 0x80, 0x2b, 0x3f, 0xfc];
/// The start of a FLAC file of the same sound.
const FLAC: [u8; 42] = [
    0x66, 0x4c, 0x61, 0x43, 0x00, 0x00, 0x00, 0x22, 0x12, 0x00, 0x12, 0x00, 0x00, 0x04, 0x6d, 0x00,
    0x05, 0x08, 0x0a, 0xc4, 0x42, 0xf0, 0x00, 0x00, 0x33, 0xae, 0x36, 0x56, 0x7c, 0x61, 0x37, 0xe8,
    0xd5, 0x78, 0xc4, 0x31, 0xed, 0x19, 0x1f, 0xd8, 0x5f, 0xf5,
];

fn without_adts(packet: &[u8]) -> Result<Vec<&[u8]>, DeviceError> {
    let pieces = Sound::without_adts(packet)?;
    Ok(pieces.into_iter().map(|(_, piece)| piece).collect())
}

fn traits(format: AudioFormat, packet: &[u8]) -> Option<(u32, u16)> {
    let sound = Sound::new(&format, packet).ok()?;
    Some((sound.sample_rate, sound.channels))
}

fn described(codec: AudioCodec, description: &[u8]) -> Option<(u32, u16)> {
    traits(AudioFormat::new(codec).description(description), &[1, 2, 3])
}

#[test]
fn a_real_adts_packet() {
    let mut packet = ADTS.to_vec();
    packet.resize(0x2b << 3 | 0x3f >> 5, 7);
    let sound = Sound::new(&AudioCodec::Aac.into(), &packet).unwrap();
    assert_eq!((sound.sample_rate, sound.channels), (44_100, 2));
    // AAC-LC, 44100, stereo.
    assert_eq!(sound.description, Some(vec![0x12, 0x10]));

    let pieces = without_adts(&packet).unwrap();
    assert_eq!(pieces, [&packet[7..]]);
    let again = with_adts(pieces[0], 44_100, 2).unwrap();
    assert_eq!(again, packet);
}

#[test]
fn adts_with_a_checksum_and_several_frames() {
    let mut packet = with_adts(&[9, 9, 1, 2, 3], 48_000, 1).unwrap();
    // The checksum is the two nines.
    packet[1] = 0xf0;
    packet.extend(with_adts(&[4, 5], 48_000, 1).unwrap());
    assert_eq!(without_adts(&packet).unwrap(), [&[1, 2, 3][..], &[4, 5]]);
    packet.pop();
    assert!(without_adts(&packet).is_err());
}

#[test]
fn what_adts_cannot_say() {
    assert!(with_adts(&[], 44_000, 2).is_none());
    assert!(with_adts(&[], 48_000, 0).is_none());
    assert!(with_adts(&[], 48_000, 7).is_none());
    assert!(with_adts(&[0; 8184], 48_000, 8).is_some());
    assert!(with_adts(&[0; 8185], 48_000, 8).is_none());
}

#[test]
fn audio_specific_configs() {
    let aac = |config: &[u8]| described(AudioCodec::Aac, config);
    assert_eq!(aac(&[0x12, 0x10]), Some((44_100, 2)));
    assert_eq!(aac(&[0x11, 0x88]), Some((48_000, 1)));
    // Eight channels are configuration 7.
    assert_eq!(aac(&[0x11, 0xb8]), Some((48_000, 8)));
    // HE-AAC, which names the rate of its core first.
    assert_eq!(aac(&[0x2b, 0x92, 0x08, 0x00]), Some((22_050, 2)));
    // 44100 written out: index 15, 24 bits, two channels.
    assert_eq!(aac(&[0x17, 0x80, 0x56, 0x22, 0x10]), Some((44_100, 2)));
    assert_eq!(aac(&[0x17, 0x80, 0x56, 0x22]), None);
    // Index 13 is reserved.
    assert_eq!(aac(&[0x16, 0x90]), None);
    assert_eq!(aac(&[0x12]), None);
}

#[test]
fn opus_with_and_without_a_head() {
    let mut head = opus_head(2);
    // What `ffmpeg` writes, but for the samples to skip.
    let real = [
        0x4f, 0x70, 0x75, 0x73, 0x48, 0x65, 0x61, 0x64, 1, 2, 0x38, 1, 0x80, 0xbb, 0, 0, 0, 0, 0,
    ];
    head[10..12].copy_from_slice(&[0x38, 1]);
    assert_eq!(head, real);
    head[9] = 6;
    assert_eq!(described(AudioCodec::Opus, &head), Some((48_000, 6)));
    assert_eq!(described(AudioCodec::Opus, &head[..18]), None);
    head[9] = 0;
    assert_eq!(described(AudioCodec::Opus, &head), None);

    // The first byte of a packet: full band for 20 ms, with one and two channels.
    let sound = Sound::new(&AudioCodec::Opus.into(), &[0xfc, 0xff]).unwrap();
    assert_eq!((sound.channels, sound.description), (2, Some(opus_head(2))));
    assert_eq!(traits(AudioCodec::Opus.into(), &[0xf8]), Some((48_000, 1)));
    assert_eq!(traits(AudioCodec::Opus.into(), &[]), None);
}

#[test]
fn flac_needs_the_start_of_the_file() {
    assert_eq!(described(AudioCodec::Flac, &FLAC), Some((44_100, 2)));
    assert_eq!(described(AudioCodec::Flac, &FLAC[..20]), None);
    assert_eq!(described(AudioCodec::Flac, &FLAC[4..]), None);
    assert_eq!(traits(AudioCodec::Flac.into(), &[0xff, 0xf8]), None);
}

#[test]
fn mp3_headers_of_a_real_encoder() {
    let mp3 = |packet: &[u8]| traits(AudioCodec::Mp3.into(), packet);
    assert_eq!(mp3(&[0xff, 0xfb, 0x54, 0xc4]), Some((48_000, 1)));
    // MPEG-2 has half the rates, and MPEG-2.5 a quarter.
    assert_eq!(mp3(&[0xff, 0xf3, 0x80, 0x64]), Some((22_050, 2)));
    assert_eq!(mp3(&[0xff, 0xe3, 0x80, 0x64]), Some((11_025, 2)));
    // A reserved version, a reserved rate, AAC, and too few bytes.
    assert_eq!(mp3(&[0xff, 0xeb, 0x80, 0x64]), None);
    assert_eq!(mp3(&[0xff, 0xfb, 0x5c, 0xc4]), None);
    assert_eq!(mp3(&ADTS), None);
    assert_eq!(mp3(&[0xff, 0xfb, 0x54]), None);
}

proptest! {
    #[test]
    fn adts_goes_on_and_off(
        sound in prop::collection::vec(any::<u8>(), 0..600),
        rate in prop::sample::select(vec![96_000, 48_000, 44_100, 22_050, 8_000, 7_350]),
        channels in prop::sample::select(vec![1_u16, 2, 3, 4, 5, 6, 8]),
    ) {
        let packet = with_adts(&sound, rate, channels).unwrap();
        prop_assert_eq!(without_adts(&packet).unwrap(), [&sound[..]]);
        prop_assert_eq!(traits(AudioCodec::Aac.into(), &packet), Some((rate, channels)));
    }

    #[test]
    fn random_sound_never_panics(
        mut bytes in prop::collection::vec(any::<u8>(), 0..60),
        start in prop::sample::select(vec![&[][..], &ADTS, b"OpusHead", b"fLaC", &[0xff]]),
    ) {
        bytes.splice(0..0, start.iter().copied());
        for codec in [AudioCodec::Aac, AudioCodec::Opus, AudioCodec::Mp3, AudioCodec::Flac] {
            _ = Sound::new(&codec.into(), &bytes);
            _ = Sound::new(&AudioFormat::new(codec).description(bytes.clone()), &[]);
        }
        _ = without_adts(&bytes);
    }
}

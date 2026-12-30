# incular-codec

The system's own video and audio encoders and decoders, with the same calls on
every platform. Applications reach them as `incular::codec`, with the feature
`codec`.

Each is a stream that reads another stream, so a camera plugs into an encoder,
and a decoder into the screen:

```rust
use incular_codec::{self as codec, VideoCodec, VideoOptions};
use incular_platform::device::{DeviceError, DeviceEvents};
use incular_video::VideoFrame;

/// The camera's `frames()` as an H.264 file that players open.
async fn film(frames: DeviceEvents<VideoFrame>) -> Result<Vec<u8>, DeviceError> {
    let options = VideoOptions::new(VideoCodec::H264).bitrate(4_000_000);
    let mut packets = codec::encode_video(options, frames);
    let mut file = Vec::new();
    while let Some(packet) = packets.try_next().await? {
        file.extend_from_slice(packet.data());
    }
    Ok(file)
}
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Android 8+, iOS 16+, macOS, Windows, Linux (GStreamer, loaded when used) and browsers (WebCodecs). Any other target answers `Unsupported`. |
| Ownership | The system's video and audio encoders and decoders, as streams. |

## What each system does

| System | Video through | Sound through |
| --- | --- | --- |
| Android | MediaCodec | MediaCodec |
| iOS, macOS | VideoToolbox | AudioToolbox |
| Windows | Media Foundation | Media Foundation |
| Linux | the plugins of GStreamer that are installed | the same |
| Web | WebCodecs | WebCodecs |

Which codecs there are is up to the system, the device and what the user
installed. `can_decode` and `can_encode` ask. H.264 and AAC are nearly
everywhere; no system is asked to encode MP3 or FLAC.

- Nothing runs ahead of the reader but a few inputs. Dropping a stream stops its
  codec, and `finish` lets the rest come out first.
- H.264 and H.265 go into the decoder as files have them (`VideoFormat::description`
  with the `avcC` or `hvcC` box) or in Annex B, and come out of the encoder in
  Annex B with their headers in front of every key frame.
- AAC goes in with a description or with ADTS headers, and comes out with ADTS
  headers.
- The shared code reads the headers of all five video codecs, so that every
  system starts at a key frame and follows a change of the size.
- A frame may lie in any layout, sideways or cropped. The encoder gets it
  upright, in the size of the video and in the colors of the first frame.
- A damaged packet costs the frames up to the next key frame, not the stream.
- There is no reader or writer for MP4, WebM or other files in it.

`TestCodecs` stands in for the system in tests, and `fake` for one that fails.
`tests/unit/` holds headers of real encoders, and `tests/round_trip.rs` uses the
codecs of the computer it runs on.

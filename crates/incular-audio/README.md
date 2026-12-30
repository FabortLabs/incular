# incular-audio

The device's microphones, and sound that the app makes as it plays, with the
same calls on every platform. Applications reach it as `incular::audio`, with
the feature `audio`.

```rust
use incular_audio as audio;
use incular_platform::device::DeviceError;

/// Records until `is_done`, then plays it back.
async fn echo(is_done: impl Future<Output = ()>) -> Result<(), DeviceError> {
    let recording = audio::microphone().await?.record();
    is_done.await;
    // The recording kept the microphone on, and turns it off here.
    let recorded = recording.finish();
    audio::play(recorded.source()).await?.finished().await
}
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Android 8+ (AAudio), iOS 16+ and macOS (Audio Queue Services), Windows (WASAPI), Linux (PulseAudio or PipeWire) and browsers (Web Audio). Any other target answers `Unsupported`. |
| Ownership | Microphones, and sound that the app makes as it plays. |

## What each system does

| System | Through | Who runs the app's closure |
| --- | --- | --- |
| Android | AAudio | AAudio's thread |
| iOS, macOS | Audio Queue Services | the queue's thread |
| Windows | WASAPI, shared with other apps | a thread for each sound |
| Linux | PulseAudio's client library, loaded when it is first used; PipeWire answers it too | a thread for each sound |
| Web | an audio worklet, which gets the samples by messages | the page's thread |

- The handles end it: dropping the last `Microphone` or `Recording` turns the
  microphone off, and dropping the last `Playback` stops the sound.
- The system converts the rate and the channels. Only Firefox does not, for a
  microphone, so this does it there.
- When the user plugs in a headset, sound goes on there.
- A microphone that the app chose by its id ends with `Unavailable` when it is
  pulled out; no other takes its place. The default one ends too on Windows,
  macOS and the web. Linux, Android and iOS go on with the next microphone, and
  end if there is none. What the speakers play never takes its place.
- After a phone call, or when the user comes back to the app, an iPhone's sound
  and microphone go on by themselves. If that fails, they end with an error.
- Android leaves Bluetooth headsets out of `microphones()`, because they hear
  only during calls.
- While a microphone is open on an iPhone, Bluetooth headphones play in the
  quality of a telephone.
- Echo cancellation, noise suppression and automatic volume are off
  everywhere. There are no encoders here.

`TestAudio` stands in for a device in tests, and `fake` for one that fails.

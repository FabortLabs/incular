# Android stylus handwriting and selection handles

All five pinned `widgets/editable_text_scribe_test.dart` originals
passed. Flutter uses an Android target-policy variant with a mocked
Scribe host. The native counterparts mount an actual directioned
EditableText with the standard selection gesture builder and a recording
host, then send typed stylus, touch, and mouse packets.

- A pen tap on an editable Android field asks whether handwriting can
  start. An affirmative result starts one session after caret selection,
  before release. A negative result queries once and never starts.
- A mouse contact never queries. A disabled handwriting option or a
  non-Android target also leaves the host untouched.
- Both a collapsed and a ranged selection handle keep their pen
  drags. The collapsed caret moves without making a range; the end
  handle extends the range without moving its base. Neither queries
  or starts handwriting.

The three routing checks and two real handle cases, plus 14 neighboring
editor pointer/selection cases, passed. This first comparison covers
framework-to-host requests with an in-process host, not the physical
Android keyboard, its recognition output, or a particular digitizer.

## Android host handoff

The mobile engine now binds the Android host's capability check to the
owning window and queues a single accepted start. The Android shell drains
and applies the editor's native text-input commands before starting the
session on that same input view. The Kotlin capability method uses
`InputMethodManager.isStylusHandwritingAvailable` from API 34;
the guarded start calls `startStylusHandwriting` from API 33, matching the
pinned engine's platform APIs and safe capability rule.

The focused mobile engine test mounts the editor without a GPU surface,
feeds a real pen Down and Up, and observes a SetClient command before
the requested one-shot start is drained. The second drain and pen release
produce no duplicate, and the capability query ran once. All seven
engine tests passed. The full Android cross-check still stops before
the embedder crate because the cloud lacks the NDK clang compiler.
The Kotlin application and physical IME recognition remain unverified.

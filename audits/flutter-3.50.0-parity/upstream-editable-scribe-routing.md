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

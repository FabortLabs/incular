# incular-phone-harness

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | An app that UI tests drive on a phone, to check what the system sees of it. |
| API class | application; this package is a tool, not a framework re-export surface. |
| Support | Development tool; the tests need an iOS simulator. CI runs them on macOS. |

## Usage

A page with one of each thing a phone's own services deal with. The tests in
`ios/PhoneTests` drive it with XCTest, which sees the same accessibility
elements as VoiceOver, types on the real keyboard, turns the device and taps
the status bar. They cover what only iOS can answer; what the elements say in
a given situation is covered by `crates/incular-ios/tests/accessibility.rs`.

```sh
cd harness/phone
cargo incular build ios
xcrun simctl install booted ../../target/incular/phone_harness/ios/phone-harness.app
cd ios && xcodebuild test -project PhoneTests.xcodeproj -scheme PhoneTests \
  -destination 'platform=iOS Simulator,name=iPhone 16'
```

On Android the page is a quick way to try TalkBack: `cargo incular run
android`, then `adb shell uiautomator dump` prints its virtual views.

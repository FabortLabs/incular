# Foundation compute and native target identity

All five original `foundation/isolates_test.dart` registrations passed
unchanged with a package resolver available to their child Dart processes.
The first run exposed only a reference environment issue: Dart VM could
not resolve the Flutter package in the scripts. A temporary generated
package configuration fixed the lookup without changing the pinned tests.

| Original | Native comparison |
| --- | --- |
| :180 `compute()` (partial) | A real background thread runs synchronous, asynchronous and nested work, preserving success, typed error, panic transport, optional result, closure capture and its configured worker name. The native API rejects invalid messages, closure captures, results and errors at compile time instead of serializing them into a Dart isolate error; the original's VM-specific failure mechanics are not claimed. |
| :213 `with valid message` | A real channel moved into the background worker delivers the correct value and has no remaining sender after completion. |
| :216 `with invalid message` (partial) | Compile-fail coverage blocks non-transferable ownership before any worker can be created. Dart's runtime VM port checks have no exact native equivalent. |
| :219 `with valid error` | A real worker returns a typed error and its owned channel closes rather than lingering. |
| :222 `with invalid error` (partial) | Compile-time transfer checks reject an untransferable error; native runtime cancellation separately proves that discarding a result releases the retained waker and does not interrupt an already-running worker. |
| `foundation/constants_test.dart:9` `isWeb is false for flutter tester` | The native test program reads `IS_WEB == false`; the unchanged pinned native reference passed. |

Native tests: five cases in `flutter350_compute` and four targeted
compile-fail doctests. No runtime, executor or workspace-wide test
suite was needed.

## Browser scheduling

Pinned Flutter's `_isolates_web.dart` yields before calling user code on
the browser event loop. Its returned future isn't responsible for
starting work: ignoring the reply still runs the callback. The authored
Flutter test passed in headless Chrome, checking the deferred callback,
exact result, detached side effect, and preserved error.

The same browser host ran the compiled Incular WASM. Before the fix an
immediate first poll ran the callback, making the probe fail. After the
fix the first poll is pending without invoking the callback, awaiting
returns 42, discarding the result still runs the callback exactly once,
and a callback that itself suspends can resume with local state intact.
The browser executor owns the scheduled callback independently of the
reply channel. This is not a Web Worker or a promise of a rendered frame
before compute. The native worker behavior remains covered separately.
The two browser probes are authored follow-ups and add no paired
upstream registration credit.

```sh
CHROME_EXECUTABLE=/path/to/chrome \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh web-probe \
  foundation_compute_web_test.dart 'compute yields and runs even when its result is discarded'
bash audits/flutter-3.50.0-parity/native-probes/browser-compute/run.sh /path/to/chrome
cargo test --locked --offline -j1 -p incular-core --test flutter350_compute -- --test-threads=1
```

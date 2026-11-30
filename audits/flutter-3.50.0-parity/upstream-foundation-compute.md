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

# SliverGeometry concise diagnostics

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:689`. The original test passed, including the exact zero, visible, and hidden strings.

Rust `Display` now emits those ordered fields and suppresses values at their diagnostic defaults without changing the full Rust `Debug` structure. The additional authored Flutter/Rust fixture checks negative paint extent, visible zero extent, invisible positive extent, explicit origin and hit extent, overflow/correction, Infinity, and a decimal midpoint. Diagnostics display invalid geometry for diagnosis rather than normalizing it away.

Five focused protocol tests and three existing sliver tests passed. The authored edge probe is excluded from the original registration count. No full workspace tests were run.

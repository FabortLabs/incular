# Design-neutral radio behavior

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/radio_tester_test.dart`.

All seven unchanged tests passed. The paired fixture uses the mounted
Widgets-layer RawRadio and RadioGroup, not Material. It supplies the same
18 × 18 widget extent containing a centered 10 × 10 round indicator.

- :12 and :36: physical taps choose value 0 then 1 and leave a disabled
  radio unchanged while its enabled sibling still works.
- :61 and :100: the retained semantic nodes expose mutually exclusive
  membership and the exact checked and enabled flags before and after
  activation.
- :117: the caller's 18 × 18 visual extent is preserved.
- :128 and :145: an application-owned FocusNode takes actual runtime
  focus, the explicit registry sees exactly one live client, and removing
  the widget unregisters it and stops its focus without disposing that
  external node.

All sixteen focused native radio scope and raw-radio tests passed.

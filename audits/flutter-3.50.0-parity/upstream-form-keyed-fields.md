# Keyed form fields and validator replacement

The unchanged `widgets/form_test.dart:1531,2122` passed on the pinned
framework. All 32 focused native widget-form tests passed.

- **:1531:** Keep the same mounted empty field and its registration
  while changing its validator from absent, to rejecting, to absent.
  Actual explicit validation initially reports success, then renders
  `test_error`, then clears that error and returns success after the
  validator is removed. Before this fix, omitting the new validator
  did not remove the old callback from the retained field.
- **:2122:** Four mounted fields with the original keys and values
  are collected as strings or integers by their declared Rust types.
  Updating name, email, animal, and age by the registered handle
  yields the same four final values as the pinned original. The
  neutral native views also render all four new values. No design
  system is used by the native test.

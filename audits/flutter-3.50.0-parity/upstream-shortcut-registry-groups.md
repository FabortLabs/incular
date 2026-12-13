# ShortcutRegistrar grouping, token lifetime and editor priority

| Original line and registration in widgets/shortcuts_test.dart | Native test | Comparison |
| --- | --- | --- |
| 1854 `ShortcutRegistrar doesn't override text field shortcuts` | `a_registered_control_a_does_not_override_the_focused_editors_select_all` | A real focused EditableText contains Testing with a collapsed caret at 7. The native Control-A selects [0, 7] without calling the application's competing registration or changing focus; an unrelated registered B still works. Before the fix, the registry callback fired instead of yielding to the editor. |
| 2038 `ShortcutRegistrar Updating shortcuts triggers dependency rebuild` | `replacing_a_registration_group_rebuilds_a_mounted_dependent_with_the_new_keys` | A retained consumer reads both keys, then just A, then both again after two group changes. B stops and resumes handling actual focus-routed key events; an identical replacement does not rebuild. |
| 2109 `ShortcutRegistrar using a disposed token asserts` | `a_disposed_registration_token_cannot_replace_or_readmit_bindings` | Explicit disposal removes the existing key and rejects both empty and nonempty attempts to use the stale token, without reactivating the focused binding. |
| 2121 `ShortcutRegistrar setting duplicate bindings asserts` | `duplicate_registrations_are_rejected_atomically_without_displacing_the_original` | A duplicate with another owner or within one incoming group is rejected atomically. A distinct provisional key from the rejected batch is not visible, and the original callback still handles its key. |

Native batch validation is typed and leaves the registry unchanged on error.
Existing permissive single-key extension registration remains separate. The
registry coalesces dependency notification after the frame. Runtime
editor-chord priority bypasses only the application registrar callbacks;
explicit focused Shortcuts/Actions, ordinary focus handling and unreserved
app keys retain their behavior.

All four pinned originals passed. The focused native registrar target
and its explicit shortcut/text routing and IME regressions passed.

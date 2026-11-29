# iOS credential Autofill hints default to autocorrect off

The three pinned EditableText originals at
`widgets/editable_text_test.dart:4562,4589,4616` passed with the iOS
variant. An editor with username, password, or newPassword Autofill
hints defaults to autocorrect off on native iOS. Any credential hint
can select that default, not just the first one; newUsername and
an empty hint list do not. Explicit true or false wins, and the
default is unchanged for Android, macOS and web.

The old native inference looked only at the Rust compilation target,
so an editor in an iOS-targeted runtime could publish autocorrect true
to its active client. The input snapshot now resolves the inherited
default against the actual editor target. The real Runtime tests
inspect its outgoing native keyboard configuration and verify that
retargeting a focused editor refreshes it without moving focus or
reopening the keyboard.

Twenty-nine focused keyboard, Autofill, EditableText and autocorrection
prompt tests passed. The iOS comparison selects the iOS behavior in
the framework test and the target-specific runtime path in Incular;
it does not exercise a UIKit keyboard.

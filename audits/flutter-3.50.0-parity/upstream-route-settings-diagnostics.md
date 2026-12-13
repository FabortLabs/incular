# Route settings diagnostics

Pinned Navigator :5322 and :5326 passed. A named route prints
`RouteSettings("/home", null)`; a genuinely anonymous route prints
`RouteSettings(none, null)`. Explicitly empty names still carry quotes
and remain distinct after serialization. A string argument uses its
display text, while opaque in-memory arguments remain redacted.
The default dialog is anonymous, and explicit caller settings are
preserved. Twenty-three mounted dialog checks and nineteen focused
navigation checks passed.

# TickerMode read-only notifications and value equality

Pinned originals `widgets/ticker_mode_test.dart:423,464,477,497`
passed. A retained scope exposes the effective enabled and force
values without making the lookup rebuild its caller. The notifier
survives ordinary scope updates and delivers one notification for
a changed effective value, including a change inherited from an
outer TickerMode. Reassigning the same value is silent. The
enabled-only handle does not notify on a force-only change.

Policy values compare and hash by both fields, and the existing
enabled-only read still works. Native callbacks are published
after reconciliation so listeners do not change the widget graph
during layout. All 43 focused native ticker, visibility, lifecycle
and Navigator controls passed. The notifier roots here are
explicit TickerMode scopes; Visibility continues to expose its
inherited enabled value through the ordinary value query.

An authored companion case moves the same active ticker between two sibling
scopes while keeping both scopes mounted. Changing the old scope no longer
affects muting or forced frames. Re-enabling the new scope resumes its
original elapsed time, and only that scope can force frames. This is a
behavior-level check beyond the original replacement tests, not an extra
upstream registration.

# Inherited lookup on branch flips and bare notifier events

Reference: unmodified `packages/flutter/test/widgets/inherited_test.dart`
at `ab2912035e160d9cad6306df307576da6128ebdb`.

- :197 changes the active nested scope through its mounted state setter: its
  child reads 3, an idle frame produces no build, the other branch reads 2,
  and the original branch reads 3 when restored.
- :254, :321, and :376 check the same sequence on a globally keyed container
  alternately containing two builders or the same builder, and on a globally
  keyed builder directly. Each move keeps the keyed element and resolves
  its dependency against the new ancestry.
- :544 performs a tracked lookup without reading notifier state. Bare
  notifications rebuild it; repeated presentations and idle frames do not.
  Replacing the notifier with None rebuilds exactly once and detaches the
  old subscription. An untracked lookup and a nearer empty scope also work.

All five exact Flutter registrations passed on Linux. The four mounted
branch fixtures, two notifier fixtures, and nine neighboring Incular tests
passed serially.

# Allocation identity keys

The pinned `widgets/framework_test.dart:34` ObjectKey control passed.
Two separately constructed native keys over the same shared object
compare and hash alike and have a single-line description. A different
allocation with equal contents remains unequal. Changing the shared
contents does not alter identity, and a retained key keeps the object
alive.

A mounted pair of equal-valued objects is reordered. Both element IDs
survive and their actual layout origins move from 0 and 10 to 10 and 0.
This exercises the retained key map, rather than only the constructor.
The old KeyObject alias stays value-based for source compatibility.
Sixteen focused native key, layout and page cases passed.

## Global object keys

Pinned `framework_test.dart:47` and `:59` passed. Native global object keys
compare and hash by allocation plus the class/state namespace, not by
the data inside the object. Their single-line diagnostics include the
class and optional state type as in Flutter, with the corresponding Rust
object type rather than Dart's type name.

A second key over the same object adopts the existing element and render
object under a new parent. A subsequent duplicate reports that precise
global object key without changing the mounted owner. PageView wrappers
use local aliases and do not claim the same global key twice. Dropping the
mounted widget releases the object because the identity registry owns only
weak references. The existing bare GlobalKey path remains unchanged.

The four focused global object key checks, sixteen key/reorder regressions,
and the DevTools and public-facade builds passed.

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

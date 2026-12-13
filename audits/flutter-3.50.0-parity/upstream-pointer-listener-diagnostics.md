# Pointer listener diagnostics

The pinned `widgets/listener_test.dart:353,376` cases report
missing parent data, constraints, and size before layout. The
default behavior is defer-to-child with no listeners. The configured
descriptor reports opaque hit testing and exactly the configured
down, move, up, hover, cancel and signal callbacks in render order,
independent of the order in which setters were called.

Native diagnostics read the actual immutable descriptor or the
live retained listener. A listener laid out inside a five-pixel
parent inset then reports its real 190×30 constraints and size.
Actual down/move/up delivery uses the same retained callback record.
A non-listener render object does not report listener diagnostics.

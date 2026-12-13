# Global-key lifecycle tracing

The pinned `widgets/framework_test.dart:1261` control passed. Native
tracing defaults to disabled. Enabling it and first mounting a key
produces no messages. Removing that key produces exactly Deactivated
and Discarding from the inactive elements list, in that order, with
the original element ID and key. The element is then unmounted.

A supplemental move preserves the mounted ID and reports adoption,
not discard. The opt-in trace only retains copyable IDs, caps buffered
events at 256, and exposes how many were omitted. Eleven focused
native lifecycle, layout and object-key checks passed.

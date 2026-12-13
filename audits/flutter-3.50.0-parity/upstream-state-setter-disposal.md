# Retained setters after disposal

The pinned defunct-setter originals at `widgets/framework_test.dart:1203`
and `:1225` passed. A live Incular setter runs its closure once and rebuilds
its owner. After the actual tree unmounts that owner, the checked API
returns a typed lifecycle error before running the closure. The older
boolean API still returns false. Neither invalidates a newly mounted
builder in the same position. The error explains asynchronous completion,
checking the mounted state after an await, and canceling the task.

Nine focused native setter, lifecycle and keyed-layout checks passed.
The standalone Dart State description at :1256 ran upstream; Incular
does not expose an equivalent unattached State constructor and display.

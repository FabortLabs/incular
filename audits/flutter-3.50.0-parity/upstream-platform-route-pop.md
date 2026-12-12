# Platform pop-route fallback

Both pinned `widgets/binding_test.dart` originals passed (:676 and
:889). A real inbound navigation message reaches the mounted route
without injecting a hardware key. When a mounted Router claims the
notification, the reply is true and the native host is not asked to
leave. Otherwise, the host method `SystemNavigator.pop` is started
with null arguments, while the incoming envelope returns false
without waiting for host acknowledgment.

The authored Flutter probe and native test each keep the host reply
pending and still finish the incoming message. A failed native method
envelope reports the original platform error with the context
“while popping route.” Late packets for a retired native window do
not initiate a host pop. All 26 focused navigation and scheduling
tests passed.

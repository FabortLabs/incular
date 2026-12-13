# Incoming platform route pushes

Nine exact originals in pinned Flutter 3.50.0
`widgets/binding_test.dart` passed (:495, :516, :540, :580, :598,
:623, :642, :660, and the observer failure at :1092). The native
companions use actual JSON MethodCodec traffic on `flutter/navigation`
and decode the success envelope. They verify both push methods return
false without a listener, listeners run in order and await completion,
the first claim stops dispatch, and a failing asynchronous listener
reports once without swallowing the route.

A typed listener is given the original parsed URI and its nullable
state. The legacy listener instead receives path, query and fragment
without authority, and uses `/` for an empty path. A separate authored
probe confirms seven Dart URI/legacy samples, including ordered
repeated query keys, escaped path and query components, a fragment,
and a relative URL. The same samples pass in the native test. A
mounted WidgetsApp Router receives a structured deep link through
its provider; its actual retained semantics move from the previous
page to the new route. Twelve focused native tests passed.

This audit covers pushes. Platform pop fallback and other method
handlers are not claimed here.

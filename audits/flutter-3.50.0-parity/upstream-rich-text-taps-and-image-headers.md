# Rich-text hit targets and mounted image request headers

The unchanged pinned Flutter `widgets/hyperlink_test.dart:10` made three
real pointer taps at offsets 2, 30, and two pixels before the end of the
laid-out line. The native runtime mounts the same three spans and uses the
same offsets and pointer-down/up phases. The two left presses increment
only the left callback, and the last press only the right callback. Native
controls also tap the measured plain middle span and immediately outside
the paragraph; neither invokes a link. This is pointer routing, not browser
navigation or a requirement to link to a URL.

The unchanged pinned `widgets/image_headers_test.dart:16` records
`flutter: flutter` on its fake HTTP request. A mounted Incular Image
now explicitly tests the same header map at the injected transport
boundary, before reading the response. Its no-header control remains
distinct. Both paths complete the pending decode and paint the resolved
3 × 2 image, with one request. No external host is contacted by the tests.
The two Flutter originals and all six focused native checks passed.

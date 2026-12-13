# Page-specific RouteObserver

The unchanged `routes_test.dart:427,447,462,471,489` originals
passed. `RouteObserver::for_pages` filters both members of each
committed active pair, so a popup above a page does not report it
as pushed over or popped back to. On a page pop the predecessor
receives `did_pop_next` before the leaving page's `did_pop`, matching
Flutter. The ordinary broad Rust observer's API remains unchanged.

The native fixtures use actual navigation pushes and pops, and
verify duplicate subscription, whole-observer unsubscription, and
last-listener removal for two separate routes. A control prevents
identical route IDs from unrelated live navigators from sharing
subscriptions. All six focused cases and six existing navigation
observer controls passed.

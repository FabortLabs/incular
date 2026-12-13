# Navigator lookup on its own mounted context

The unchanged Flutter 3.50.0 cases at `navigator_test.dart`
:3116, :3126, :3150, :3159, :3167, and :3178 all passed. Each native
positive probe inspects the actual mounted outlet element, not a
descendant builder. Pushing through the returned navigator changes
only the expected live stack: self lookup finds its navigator, while
root lookup from the nested navigator element finds the enclosing
root. :3150 has a misleading title; its body calls required
`Navigator.of`, which fails when the mounted context has no navigator.
The optional form returns no value there.

Incular already had required and optional nearest lookup and required
root lookup. The new `Navigator::maybe_root_of` completes the
nonthrowing root form without changing context traversal or making
diagnostics dependent on route contents. All seven focused native cases
and 15 adjacent route-result and stateful-transition controls passed.

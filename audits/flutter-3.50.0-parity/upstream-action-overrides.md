# Mounted action overrides

Pinned `widgets/actions_test.dart:1232,1306,1382,1433,1538,1878,2002,2066`
all pass. The native counterparts exercise the mounted ActionScope tree,
not its standalone command registry. A descendant opts into override
lookup; the closest ancestor for the same command may wrap or replace
the descendant action. A plain ancestor can override the descendant,
but stops the outer search.

Starting inside three participating scopes invokes the outer action's
prelude, the middle prelude, the inner default, the middle epilogue, then
the outer epilogue. Starting above the inner or middle mapping shortens
that chain. Repeated calls from different origins and repeated opt-in
leave no shared calling-action state. The outermost action decides whether
the chain starts; it can defer to the action it overrides. Once started,
an explicit delegate does not recheck the middle action's disabled flag.
Contextual handlers at either the outer or the middle level get the
actual calling element, including when a regular action delegates to them.

An authored native control sends a real focused Enter event through
Shortcuts; it uses the same chain and follows the outer action's key
consumption setting. The scoped lookup, shortcut dispatcher, and context
action neighbors also passed. Arbitrary override lookup contexts and Dart
generic variance failures are not claimed by this comparison.

## Subscribed lookups and delegated intent data

The pinned :1940 original and native counterpart both route the outer
action's prelude and epilogue to the original log and the middle and
inner callbacks to the replacement log. The replacement uses the same
typed routing key. A different key is rejected rather than invoking the
wrong pre-resolved chain.

An authored pinned probe shows that a runtime query with the concrete
intent sees the disabled ancestor, but the build-time no-intent getter
can still report true and its retained reader does not rebuild. Incular
uses the typed key available during subscribed lookup and reports the
effective state consistently. It invalidates readers when the relevant
action changes, observes mapping replacement along the override path,
and stops at a plain override instead of watching farther scopes.
This is an intentional reactive difference, not another upstream pair.

# incular-navigation

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Application route stacks, routing, restoration and route composition. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; duplicated widget navigation state consolidates in G. |

Stack navigation, deep-link routing, route transitions, and overlay state for
Incular.

This crate depends one-way on `incular-widgets` for widget descriptions and
retained transition layers. Widgets do not depend on navigation: applications
can use regular widget trees without a route stack, while the public facade
reexports the navigation API for the conventional application-facing surface.

## Typed routes

`#[derive(Routes)]` (in `incular-macros`) implements the `Routes` trait for an enum
of paths, and `AppRouter` shows a page for each. It mounts them with
`WidgetsAppController` below a `Router`, which brings links, history, restoration
and Back. Routes below the shown one that are not its parents go into the
`state` of its `RouteInformation`, so history and restoration bring them back.
`HostRouteInformationProvider` in `incular-widgets` is the seam to the browser:
`incular-web` connects the page's history to the first router that lives.

## Optional route restoration

`Navigator` can persist an opt-in, declarative stack through a
`RouteRegistry`. Register every route that is safe to restore with a stable
application ID and a builder which validates JSON arguments:

```rust,ignore
let home = routes.register_restorable("/home", |arguments| {
    let tab = arguments.get("tab").and_then(Value::as_str)
        .ok_or_else(|| RestorableRouteBuildError::invalid_arguments("missing tab"))?;
    Ok(Page::new(format!("home-{tab}"), build_home(tab)))
})?;

routes.navigate_restorable(
    &navigator,
    RestorableRoute::new(home, json!({ "tab": "recent" })),
)?;
```

Store `navigator.restoration_snapshot()` as one JSON value in an application
restoration scope, then load it before mounting UI and call
`RouteRegistry::restore_navigator_or`. The snapshot contains only the
versioned stack order, stable route IDs, JSON arguments/state, optional stable
route-scope keys, and active-route index. It never contains route builders,
widgets, runtime `RouteId`s, transitions, or overlays.

An unregistered route is transient. A snapshot stops at the first transient
entry so dialogs, context menus, tooltips, and arbitrary ordinary routes do
not reappear after restart. During restore, an unknown route or invalid
arguments truncates the saved stack to its longest valid prefix. If its root
cannot be rebuilt, `restore_navigator_or` installs the explicit fallback page;
the Navigator never receives an empty invalid restored stack.

Dynamic restorable route instances can carry a `RouteScopeKey`, a validated
single restoration-path segment supplied by the application. For routes
registered with `register_restorable_with_scope_cleanup`, a deliberate
`Navigator::pop` invokes the optional `set_route_scope_cleanup` bridge with
that stable key. Connect that bridge to the runtime restoration manager to
remove the route's own scope. Declarative `set_pages` reconciliation does not
trigger cleanup, so a temporary unmount or rebuild cannot erase persisted
state.

Route snapshots are small declarative session state, not secure storage. Do
not put passwords, tokens, files, images, or other secrets in route arguments
or route state.

## Nested back dispatch and observers

`Navigator::observe` registers a lifetime-scoped callback for push, pop,
replace, and active-route changes. Keep the returned `NavigatorObserver` token
for as long as the callback is needed; dropping it unregisters the observer.

Independent nested stacks use `BackDispatcher`. Attach a child dispatcher to
its parent and mark the focused child active. `dispatch_back()` then tries the
deepest active navigator first and walks outward only when that child cannot
pop, so one platform back event can never pop two stacks. `set_pop_guard`
supports unsaved-work confirmation by returning `PopDecision::Deny` until an
application is ready to permit the route mutation.

### Awaiting route results

`Navigator::push_with_result::<T>(route)` returns a `PendingRoute<T>`.
Use its `id()` with `Navigator::remove_route_with_result(id, value)`;
`remove_route_below_with_result(anchor, value)` completes the result of the
route below the anchor instead. A missing route or a wrong type returns
the value without changing the stack. The caller can await `pending.wait()`.
Retiring the route without a supplied value completes the wait with `None`.

`Navigator::set_request_focus(false)` disables automatic focus on new
routes. An explicit route-level focus preference overrides the navigator.
Changing the preference does not itself move focus.

Use `push_with_result_or_else` when a route should supply its current
value on dismissal without an explicit result. The fallback runs once
on retirement, not on push or a local-history-only Back.

Within a mounted outlet, `Navigator::of(context)` and
`Navigator::root_of(context)` select the nearest and outermost
Navigator respectively. `Navigator::maybe_of(context)` is the
non-panicking nearest lookup.

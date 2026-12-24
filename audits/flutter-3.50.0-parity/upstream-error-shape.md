# Error shape: Flutter throws, Incular rejects with a typed result

Decision (maintainer, 2026-12-08): where Flutter reports a misuse by
throwing or asserting, Incular keeps the Rust shape. The public API returns
a typed error, rejects the misuse at compile time, or returns a checked
`false`/`None`. A strict lookup that Flutter documents as throwing panics,
and it is paired with a `try_`/`maybe_` form that returns the error.
This follows the error and panic policy in
[CONTRIBUTING.md](../../CONTRIBUTING.md): mistakes by application authors
return structured errors.

A registration counts as a paired match under this decision only when the
original evidence shows that:

- Incular rejects the same misuse that Flutter rejects;
- the rejection leaves the same state Flutter's leaves (nothing mounted,
  sent or mutated by the rejected call), and valid follow-up use behaves
  the same; and
- the only remaining difference is how the error is delivered: a typed
  value, a compile error or a checked return instead of a Dart exception,
  assertion or global error-hook report, plus the error's wording.

Registrations where Incular accepts input that Flutter rejects, behaves
differently after the error, or lacks the API under test stay open. They
include the reorderable callback and extent conflicts (Incular replaces
instead of rejecting), restoration data lifetime, and the page-view pump count. Error *wording* and debug text are
tracked separately.

## Accepted registrations

Each row links the comparison that verified the native rejection and its
previous disposition.

| Registration | Scenario | Incular's rejection | Verified in (previous disposition) |
| --- | --- | --- | --- |
| `tween_test.dart:12` | throws flutter error when tweening types that do not fully satisfy tween requirements - Object | compile-time rejection | [paired-mismatch](upstream-tween-style.md#typed-interpolation-contracts) |
| `tween_test.dart:31` | throws flutter error when tweening types that do not fully satisfy tween requirements - Color | compile-time rejection | [paired-mismatch](upstream-tween-style.md#typed-interpolation-contracts) |
| `tween_test.dart:54` | throws flutter error when tweening types that do not fully satisfy tween requirements - Rect | compile-time rejection | [paired-mismatch](upstream-tween-style.md#typed-interpolation-contracts) |
| `tween_test.dart:80` | throws flutter error when tweening types that do not fully satisfy tween requirements - int | compile-time rejection | [paired-mismatch](upstream-tween-style.md#typed-interpolation-contracts) |
| `assertions_test.dart:206` | Malformed FlutterError objects | typed error | [paired-mismatch](upstream-foundation-error-details.md#typed-summaries-and-malformed-diagnostic-parts) |
| `binding_2_test.dart:13` | BindingBase.debugCheckZone | compile-time rejection | [partial-match](upstream-foundation-diagnostics.md#binding-typed-state-live-stack-overflow-and-devtools-discovery) |
| `covariant_templates_test.dart:16` | Assignment through a covariant template throws exception | compile-time rejection | [partial-match](upstream-foundation-diagnostics.md#binding-typed-state-live-stack-overflow-and-devtools-discovery) |
| `isolates_test.dart:216` | with invalid message | compile-time rejection | [partial-match](upstream-foundation-compute.md) |
| `isolates_test.dart:222` | with invalid error | compile-time rejection | [partial-match](upstream-foundation-compute.md) |
| `pointer_router_test.dart:151` | Exceptions include router, route & event | typed error | [paired-mismatch](upstream-pointer-router.md) |
| `aspect_ratio_test.dart:97` | RenderAspectRatio: Unbounded | typed error | [paired-mismatch](upstream-render-aspect-ratio.md) |
| `box_constraints_test.dart:121` | BoxConstraints lerp from bounded to unbounded | typed error | [paired-mismatch](upstream-border-constraints-formatters.md#layout-bound-arithmetic-and-view-conversion) |
| `box_test.dart:111` | performLayout error message | compile-time rejection | [partial-match](upstream-render-box-diagnostics.md) |
| `box_test.dart:1298` | Error message when size has not been set in RenderBox performLayout should be well versed | compile-time rejection | [partial-match](upstream-render-box-diagnostics.md) |
| `box_test.dart:1329` | debugDoingBaseline flag is cleared after exception | typed error | [paired-mismatch](upstream-render-box-diagnostics.md#retrying-an-actual-baseline-after-a-layout-error) |
| `flex_test.dart:1235` | Can call methods that check overflow even if overflow value is not set | typed error | [paired-mismatch](upstream-render-final-diagnostics.md#rejected-flex-direction-and-clean-overflow-recovery) |
| `multi_view_binding_test.dart:30` | illegal add/remove renderviews | checked false/None return | [paired-mismatch](upstream-multi-view-binding.md#invalid-registration-changes-keep-the-previously-attached-view) |
| `widgets/multi_view_binding_test.dart:58` | runWidget throws if not given a View | compile-time rejection | [paired-mismatch](upstream-view-tree-shape.md#binding-entry-points-and-adopting-a-root) |
| `non_normalized_constraints_test.dart:38` | Stack parsing in non-normalized constraints error | typed error | [paired-mismatch](upstream-render-layout-edge-cases.md#source-location-for-invalid-constraint-mapping) |
| `paragraph_test.dart:827` | Asserts on unsupported gesture recognizer | compile-time rejection | [partial-match](upstream-paragraph-span-gestures.md) |
| `pipeline_owner_tree_test.dart:556` | cannot attach when already attached | compile-time rejection | [paired-mismatch](upstream-pipeline-owner-attachment.md#verified-native-ownership-and-foreign-view-isolation) |
| `pipeline_owner_tree_test.dart:584` | cannot detach when not attached | checked false/None return | [paired-mismatch](upstream-pipeline-owner-attachment.md#verified-native-ownership-and-foreign-view-isolation) |
| `pipeline_owner_tree_test.dart:590` | cannot adopt twice | compile-time rejection | [paired-mismatch](upstream-pipeline-owner-attachment.md#verified-native-ownership-and-foreign-view-isolation) |
| `pipeline_owner_tree_test.dart:597` | cannot adopt child of other parent | compile-time rejection | [paired-mismatch](upstream-pipeline-owner-attachment.md#verified-native-ownership-and-foreign-view-isolation) |
| `pipeline_owner_tree_test.dart:635` | cannot drop unattached child | checked false/None return | [paired-mismatch](upstream-pipeline-owner-attachment.md#verified-native-ownership-and-foreign-view-isolation) |
| `restoration_test.dart:343` | debugIsSerializableForRestoration | compile-time rejection | [paired-mismatch](upstream-services-value-and-messenger-boundaries.md) |
| `animated_grid_test.dart:559` | AnimatedGrid.of() and maybeOf called with a context that does not contain AnimatedGrid | panic (strict form) with typed try_/maybe_ form | [paired-mismatch](upstream-animated-grid-viewport.md#ancestor-state-lookup) |
| `box_sliver_mismatch_test.dart:11` | Sliver in a box | compile-time rejection | [paired-mismatch](upstream-box-sliver-contract.md) |
| `box_sliver_mismatch_test.dart:31` | Box in a sliver | compile-time rejection | [paired-mismatch](upstream-box-sliver-contract.md) |
| `build_scope_test.dart:161` | Setting parent state during build is forbidden | typed error | [paired-mismatch](upstream-build-scope-lifecycle.md#mounted-invalidation-boundary) |
| `build_scope_test.dart:167` | Setting state during dispose is forbidden | typed error | [paired-mismatch](upstream-build-scope-lifecycle.md#updates-from-disposal-callbacks) |
| `custom_multi_child_layout_test.dart:308` | layoutChild on non existent child | typed error | [paired-mismatch](upstream-multi-child-layout-contract.md) |
| `custom_multi_child_layout_test.dart:332` | layoutChild on invalid size constraint | typed error | [paired-mismatch](upstream-multi-child-layout-contract.md) |
| `custom_multi_child_layout_test.dart:351` | positionChild on non existent child | typed error | [paired-mismatch](upstream-multi-child-layout-contract.md) |
| `disposable_build_context_test.dart:10` | DisposableBuildContext asserts on disposed state | typed error | [paired-mismatch](upstream-build-context-lifetime.md) |
| `dispose_ancestor_lookup_test.dart:104` | findAncestorRenderObjectOfType() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `dispose_ancestor_lookup_test.dart:122` | visitAncestorElements() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `dispose_ancestor_lookup_test.dart:32` | dependOnInheritedWidgetOfExactType() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `dispose_ancestor_lookup_test.dart:50` | getElementForInheritedWidgetOfExactType() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `dispose_ancestor_lookup_test.dart:68` | findAncestorWidgetOfExactType() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `dispose_ancestor_lookup_test.dart:86` | findAncestorStateOfType() called from dispose() throws error | compile-time rejection | [partial-match](upstream-inherited-lifecycle-render.md#ancestor-queries-from-disposal) |
| `editable_text_test.dart:10218` | batch edits need to be nested properly | compile-time rejection | [paired-mismatch](upstream-editable-host-configuration.md#nested-batches-do-not-leak-intermediate-text-to-the-host) |
| `editable_text_test.dart:10238` | catch unfinished batch edits on disposal | compile-time rejection | [paired-mismatch](upstream-editable-host-configuration.md#nested-batches-do-not-leak-intermediate-text-to-the-host) |
| `editable_text_test.dart:16448` | Spell check disabled when spell check configuration specified but no default spell check service available | typed error | [paired-mismatch](upstream-default-spell-provider.md) |
| `framework_test.dart:1393` | scheduleBuild while debugBuildingDirtyElements is true | typed error | [paired-mismatch](upstream-build-during-frame.md) |
| `framework_test.dart:1776` | Widget and State properties are nulled out when unmounted | typed error | [paired-mismatch](upstream-tween-transform-and-lifecycle.md#mounted-state-resync-and-unmount) |
| `framework_test.dart:1920` | Getting the render object of an unmounted element throws | typed error | [paired-mismatch](upstream-retained-render-lifecycle.md#effective-render-lookup-after-stateful-disposal) |
| `image_test.dart:2893` | Image.file throws a non-implemented error on web | panic (strict form) with typed try_/maybe_ form | [paired-mismatch](upstream-image-constructor-cache-size.md#native-and-web-file-availability) |
| `inherited_test.dart:530` | initState() dependency on Inherited asserts | compile-time rejection | [paired-mismatch](upstream-inherited-lifecycle-render.md) |
| `media_query_test.dart:48` | MediaQuery does not have a default | panic (strict form) with typed try_/maybe_ form | [paired-mismatch](upstream-media-query-scale.md#ancestor-lookup-and-individual-dimensions) |
| `overlay_test.dart:788` | debugVerifyInsertPosition | typed error | [paired-mismatch](upstream-overlay-offstage.md) |
| `platform_menu_bar_test.dart:116` | asserts when more than one has locked the delegate | typed error | [paired-mismatch](upstream-platform-menu-structure.md#delegate-ownership) |
| `platform_view_test.dart:4389` | HtmlElementView can be instantiated | typed error | [paired-mismatch](upstream-embedded-view-composition.md#native-html-view-fallback) |
| `reorderable_list_test.dart:266` | negative itemCount should assert | compile-time rejection | [paired-mismatch](upstream-reorderable-construction.md#negative-and-zero-counts) |
| `restorable_property_test.dart:10` | value is not accessible when not registered | typed error | [paired-mismatch](upstream-restorable-properties.md#registration-checked-values) |
| `router_test.dart:234` | Router throw when passing routeInformationProvider without routeInformationParser | typed error | [paired-mismatch](upstream-router-synchronous.md) |
| `scroll_view_test.dart:1540` | ListView.builder asserts on negative childCount | compile-time rejection | [partial-match](upstream-list-builder-cache.md#constructor-validation) |
| `scroll_view_test.dart:1552` | ListView.builder asserts on negative semanticChildCount | compile-time rejection | [partial-match](upstream-list-builder-cache.md#constructor-validation) |
| `sensitive_content_error_handling_test.dart:21` | when SensitiveContentService.setContentSensitivity fails, SensitiveContentHost.register throws FlutterError but still updates calculatedContentSensitivity | typed error | [paired-mismatch](upstream-sensitive-content-host.md#rejected-native-policy-changes-and-retained-registrations) |
| `sensitive_content_error_handling_test.dart:57` | when SensitiveContentService.setContentSensitivity fails, SensitiveContentHost.unregister throws FlutterError when no SensitiveContent widgets are left in the tree | typed error | [paired-mismatch](upstream-sensitive-content-host.md#rejected-native-policy-changes-and-retained-registrations) |
| `sensitive_content_error_handling_test.dart:91` | when SensitiveContentService.setContentSensitivity fails, SensitiveContentHost.unregister throws FlutterError and still updates calculatedContentSensitivity when there are SensitiveContent widgets left in the tree | typed error | [paired-mismatch](upstream-sensitive-content-host.md#rejected-native-policy-changes-and-retained-registrations) |
| `set_state_4_test.dart:32` | setState() catches being used with an async callback | compile-time rejection | [paired-mismatch](upstream-state-setter-events-and-contract.md) |
| `set_state_5_test.dart:30` | setState() catches being used inside a constructor | compile-time rejection | [paired-mismatch](upstream-state-setter-events-and-contract.md) |
| `system_context_menu_test.dart:35` | asserts when built on an unsupported device | typed error | [paired-mismatch](upstream-system-context-menu.md#native-editor-capability-guard) |
| `system_context_menu_test.dart:65` | asserts when built on web | typed error | [paired-mismatch](upstream-system-context-menu.md#browser-hosted-ios-does-not-open-a-native-menu) |
| `system_context_menu_test.dart:750` | when supportsShowingSystemContextMenu is false, SystemContextMenu throws | typed error | [paired-mismatch](upstream-system-context-menu.md#native-editor-capability-guard) |
| `tree_shape_test.dart:19` | Providing a RenderObjectWidget directly to the RootWidget fails | compile-time rejection | [paired-mismatch](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:57` | A View cannot be a child of a render object widget | framework build error | [paired-mismatch](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:79` | The child of a ViewAnchor cannot be a View | framework build error | [paired-mismatch](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:101` | A View can not be moved via GlobalKey to be a child of a RenderObject | framework build error | [paired-mismatch](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:128` | The view property of a ViewAnchor cannot be a render object widget | compile-time rejection | [paired-mismatch](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:150` | A RenderObject cannot be moved into the view property of a ViewAnchor via GlobalKey | compile-time rejection | [partial-match](upstream-view-tree-shape.md) |
| `tree_shape_test.dart:259` | ViewCollection cannot be used inside a View | framework build error | [paired-mismatch](upstream-view-tree-shape.md#a-root-view-collection-owns-independent-windows) |
| `tree_shape_test.dart:291` | ViewCollection cannot have render object widgets as children | compile-time rejection | [paired-mismatch](upstream-view-tree-shape.md#a-root-view-collection-owns-independent-windows) |
| `two_dimensional_scroll_view_test.dart:130` | Properly assigns the PrimaryScrollController to the main axis on the correct platform | panic (strict form) with typed try_/maybe_ form | [paired-mismatch](upstream-two-dimensional-primary.md) |
| `two_dimensional_scroll_view_test.dart:26` | asserts the axis directions do not conflict with one another | typed error | [paired-mismatch](upstream-two-dimensional-scroll-contact.md#mounted-direction-and-drag-configuration) |
| `two_dimensional_viewport_test.dart:1625` | asserts against axes mismatch | typed error | [paired-mismatch](upstream-two-dimensional-viewport-guards.md) |
| `two_dimensional_viewport_test.dart:2254` | asserts vicinity is valid when children are asked to build | typed error | [paired-mismatch](upstream-two-dimensional-delegate-and-render-contracts.md) |
| `viewport_caching_test.dart:64` | Cache extent - nullx viewport | compile-time rejection | [paired-mismatch](upstream-viewport-semantics-cache.md) |
| `windowing_test.dart:346` | default WindowingOwner throws when accessing createWindowController | typed error | [paired-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:354` | default WindowingOwner throws when accessing createDialogWindowController | typed error | [paired-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:365` | DialogWindow throws UnsupportedError | typed error | [partial-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:375` | TooltipWindow throws UnsupportedError | typed error | [partial-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:385` | PopupWindow throws UnsupportedError | typed error | [partial-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:395` | SatelliteWindow throws UnsupportedError | typed error | [partial-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `windowing_test.dart:405` | Accessing WindowScope.of throws UnsupportedError | typed error | [paired-mismatch](upstream-auxiliary-window-controller-boundaries.md#disabled-windowing-and-missing-scope) |
| `delta_text_input_test.dart:65` | Invalid TextRange fails loudly when being converted to JSON - NonTextUpdate | typed error | [paired-mismatch](upstream-delta-text-input-channel.md) |
| `delta_text_input_test.dart:115` | Invalid TextRange fails loudly when being converted to JSON - Faulty deltaStart and deltaEnd | typed error | [paired-mismatch](upstream-delta-text-input-channel.md) |
| `delta_text_input_test.dart:161` | Invalid TextRange fails loudly when being converted to JSON - Faulty Selection | typed error | [paired-mismatch](upstream-delta-text-input-channel.md) |
| `delta_text_input_test.dart:214` | Invalid TextRange fails loudly when being converted to JSON - Faulty Composing Region | typed error | [paired-mismatch](upstream-delta-text-input-channel.md) |
| `restoration_bucket_test.dart:200` | claim child that is already claimed throws if not given up | typed error | [paired-mismatch](upstream-restoration-writable-buckets.md#the-two-registrations-left-open-by-the-json-store) |
| `image_provider_test.dart:54` | obtainKey errors will be caught - check location | typed error | [paired-mismatch](upstream-asset-image-cache-status.md) |
| `platform_views_test.dart:208` | reuse Android view id | typed error | [paired-mismatch](upstream-platform-view-creation-failure.md#single-claim-of-a-linked-view-id) |
| `platform_views_test.dart:625` | reuse iOS view id | typed error | [paired-mismatch](upstream-platform-view-creation-failure.md#single-claim-of-a-linked-view-id) |
| `platform_views_test.dart:662` | dispose inexisting iOS view | checked false/None return | [paired-mismatch](upstream-platform-view-creation-failure.md#disposing-the-same-ios-controller-twice) |

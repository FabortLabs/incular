# Copy and Select All on a focused custom selectable

The neutral pinned probe mounts an application-defined render selectable
in a SelectableRegion. Linux uses Ctrl and macOS uses Command. Copy with
no selection does not write to the mocked clipboard. Select All sends
Clear followed by SelectAll, keeps primary focus, and does not open
touch handles. The subsequent Copy writes exactly the selectable's
payload, including leading and trailing spaces, a newline, an accented
letter, and an emoji. It does not send another selection event.

Moving focus to a sibling while the app is resumed clears the custom
selection. Copy there does not reuse the earlier surface's content.
The pinned fixture sets lifecycle state explicitly because desktop loss
of application focus intentionally retains the selected range instead.

Incular previously sent neither custom selection event on Select All.
The focused custom boundary now receives the default text shortcuts
after application actions get their normal opportunity. Its copy reads
the live selectable's payload, not a layout fallback or an adjacent
region's snapshot. EditableText and nested ordinary selection boundaries
still own their own commands. This is not a browser clipboard or device
integration result.

All 38 expanded authored Flutter probes and 53 targeted Rust tests
passed, including ordinary copy, read-only editor behavior, and
toolbar commands. No upstream registration credit is added.
Four required headless Vulkan checks also passed for the adjacent handles,
magnifier, secondary menu, and undecorated editor-focus frames.

## Directed character, word, and document expansion

A reversed custom selection reports its start below its end. The pinned
Linux probe dispatches Shift+Right, Shift+Left, Ctrl+Shift+Right and
Ctrl+Shift+End. All four move the same physical start edge, even when
the direction reverses. A plain Right does not collapse the selection.
Without an active selection, a Shift arrow sends no event. Select All
resets the retained edge, so the first reverse key then chooses the end.

The native baseline delivered none of the four extension events. The
runtime now shares its shortcut granularity mapping with the ordinary
selection region, and the custom boundary retains the chosen endpoint.
The native regression checks all emitted event fields and focus. All
39 authored Flutter expansions and 68 targeted Rust tests passed; no
upstream registration credit is added.

## Vertical movement during a surface translation

Shift+Down starts from the custom selection end's local x=120. The
receiver reports a shorter next line at local x=45 and the whole
surface moves right by 30 px. The pinned next and previous-line
events use global x=470, not 395 or the original 440: the retained
column follows the surface but not the shortened glyph line.
A granular Shift+Left resets the preferred column, so the next
vertical event uses x=395. The logical end remains fixed as the
adjusting edge throughout.

Incular previously sent no vertical keyboard event to the custom
receiver. It now stores the preferred column in local coordinates
and maps it through the current mounted paint transform. Like the
pinned selection handler, keyboard extension finalizes its status
without retiring an unrelated pending pointer edge. All 40 authored
Flutter expansions and 69 targeted Rust tests passed, including
the neighboring ordinary moving-region and focus controls. The
additional checks do not change the original coverage count.

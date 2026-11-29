# Flutter TextStyle height validation and interpolation identity

Pinned `painting/text_style_test.dart:317`, :711, and the paragraph
direction neighbor passed again.

- The style constructor equivalent and the engine-facing paragraph
  resolution both reject NaN in debug, with the exact warning
  `TextStyle.height must not be NaN.`. A valid inherited multiplier
  is used when there is no override, and a valid override takes
  precedence. Incular also rejects NaN in its absolute-height extension.
- Nullable borrowed interpolation returns no style for two null
  endpoints and the same borrowed object for two identical endpoints.
  It does not borrow a different, merely equal object. Different
  numeric endpoints and a single absent endpoint still run the
  ordinary interpolation logic. Existing value-based tweens are unchanged.

Focused text-style contracts, nullable tween and default allocation
tests passed. Both named registrations are paired.

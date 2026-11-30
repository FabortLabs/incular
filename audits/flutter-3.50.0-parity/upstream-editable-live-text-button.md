# Live Text action on the selection toolbar

The pinned original `widgets/editable_text_test.dart:142` passed. In the
native counterpart a neutral editable field uses a custom toolbar with
one Live Text action. It is absent before the toolbar opens. A real
touch hold opens selection, the visible button takes a real touch at
its laid-out center, and the supplied Live Text handler runs exactly
once. This case exercises action delivery, not camera/OCR availability.

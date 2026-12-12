# Editable controls on rebuild and in a scrolled route

The three selected unchanged `widgets/editable_text_test.dart` originals
at :3052, :9851 and :15789 passed. Both focused neutral native tests passed.

- **:9851:** In a real pushed route, the same 20 copies of the original
  ASCII text are brought to the maximum editor scroll extent. Selecting
  the word near the end produces range 1426..1431 and opens the actual
  context menu. Backspace deletes five characters, collapses at 1426,
  closes the menu, and preserves the focused editor. The native test
  uses a neutral route, not Cupertino's transition design.
- **:15789:** A focused, right-aligned editor starts with one painted
  caret handle and produces two after a real long press. Replacing the
  controls paints precisely two handles from the new builder and none
  from the old builder, without collapsing the selected word or losing
  focus. The native styles are simple colored controls; the specific
  Material and Cupertino painters are not compared.
- **:3052, scope-excluded:** The fixture asserts the contents of the
  legacy Cupertino design-system toolbar. Its four absent buttons are
  not credited as neutral editable behavior.

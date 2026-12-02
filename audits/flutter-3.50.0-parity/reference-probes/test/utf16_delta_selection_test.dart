import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object> delta(
  String old,
  String replacement,
  int start,
  int end,
  int base,
  int extent, {
  int composingBase = -1,
  int composingExtent = -1,
  bool directional = false,
}) => <String, Object>{
  'oldText': old,
  'deltaText': replacement,
  'deltaStart': start,
  'deltaEnd': end,
  'selectionBase': base,
  'selectionExtent': extent,
  'selectionAffinity': directional
      ? 'TextAffinity.upstream'
      : 'TextAffinity.downstream',
  'selectionIsDirectional': directional,
  'composingBase': composingBase,
  'composingExtent': composingExtent,
};

void main() {
  test(
    'Delta application retains reversed UTF-16 selection and composition',
    () {
      final TextEditingDelta replace = TextEditingDelta.fromJSON(
        delta(
          'a😀b',
          'e\u0301',
          1,
          3,
          3,
          1,
          composingBase: 1,
          composingExtent: 3,
          directional: true,
        ),
      );
      final TextEditingValue first = replace.apply(TextEditingValue.empty);
      expect(first.text, 'ae\u0301b');
      expect(
        first.selection,
        const TextSelection(
          baseOffset: 3,
          extentOffset: 1,
          affinity: TextAffinity.upstream,
          isDirectional: true,
        ),
      );
      expect(first.composing, const TextRange(start: 1, end: 3));

      final TextEditingDelta metadata = TextEditingDelta.fromJSON(
        delta(first.text, '', -1, -1, 2, 2),
      );
      final TextEditingValue second = metadata.apply(first);
      expect(second.text, first.text);
      expect(second.selection, const TextSelection.collapsed(offset: 2));
      expect(second.composing, TextRange.empty);
    },
  );

  test('Dart can represent an edit that splits a UTF-16 surrogate pair', () {
    final TextEditingDelta edit = TextEditingDelta.fromJSON(
      delta('a😀b', 'x', 2, 3, 3, 3),
    );
    final TextEditingValue result = edit.apply(TextEditingValue.empty);
    expect(result.text.codeUnits, <int>[97, 0xd83d, 120, 98]);
  });
}

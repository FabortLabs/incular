import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('extended clusters do not erase UTF-16 coordinates inside a scalar', () {
    final formatter = LengthLimitingTextInputFormatter(
      1,
      maxLengthEnforcement: MaxLengthEnforcement.enforced,
    );
    const rainbow = '\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}';
    const accents = 'e\u{0301}';
    const newValue = TextEditingValue(
      text: '$rainbow${accents}X',
      selection: TextSelection(
        baseOffset: 9,
        extentOffset: 1,
        affinity: TextAffinity.upstream,
        isDirectional: true,
      ),
      composing: TextRange(start: 2, end: 8),
    );
    final result = formatter.formatEditUpdate(TextEditingValue.empty, newValue);
    expect(result.text, rainbow);
    expect(result.selection.baseOffset, 1);
    expect(result.selection.extentOffset, 6);
    expect(result.selection.affinity, TextAffinity.upstream);
    expect(result.selection.isDirectional, isTrue);
    expect(result.composing, const TextRange(start: 2, end: 6));

    const noSelection = TextEditingValue(text: '${accents}X');
    final accented = formatter.formatEditUpdate(
      TextEditingValue.empty,
      noSelection,
    );
    expect(accented.text, accents);
    expect(accented.selection.baseOffset, -1);
    expect(accented.selection.extentOffset, -1);
  });

  test(
    'old value retention and IME composition still decide whether to truncate',
    () {
      const old = TextEditingValue(
        text: '\u{1f984}',
        selection: TextSelection.collapsed(offset: 1),
      );
      const newValue = TextEditingValue(
        text: '\u{1f984}X',
        selection: TextSelection.collapsed(offset: 3),
        composing: TextRange(start: 2, end: 3),
      );
      final deferred = LengthLimitingTextInputFormatter(
        1,
        maxLengthEnforcement: MaxLengthEnforcement.truncateAfterCompositionEnds,
      );
      expect(deferred.formatEditUpdate(old, newValue), old);
      expect(
        deferred.formatEditUpdate(TextEditingValue.empty, newValue),
        newValue,
      );
      final finalValue = deferred.formatEditUpdate(
        newValue,
        newValue.copyWith(composing: TextRange.empty),
      );
      expect(finalValue.text, '\u{1f984}');
      expect(finalValue.selection.extentOffset, 2);
    },
  );
}

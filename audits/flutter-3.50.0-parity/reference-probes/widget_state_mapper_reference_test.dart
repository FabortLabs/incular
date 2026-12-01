import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'direct mapper distinguishes ordered resolution from mapping equality',
    () {
      const first = WidgetStateMapper<String>(<WidgetStatesConstraint, String>{
        WidgetState.hovered: 'hover',
        WidgetState.any: 'default',
      });
      const second = WidgetStateMapper<String>(<WidgetStatesConstraint, String>{
        WidgetState.any: 'default',
        WidgetState.hovered: 'hover',
      });
      expect(first, second);
      expect(first.hashCode, second.hashCode);
      expect(first.resolve(<WidgetState>{WidgetState.hovered}), 'hover');
      expect(second.resolve(<WidgetState>{WidgetState.hovered}), 'default');
      expect(first.resolve(<WidgetState>{}), 'default');

      final overwritten = <WidgetStatesConstraint, String>{
        WidgetState.hovered: 'old',
        WidgetState.any: 'default',
      }..[WidgetState.hovered] = 'new';
      final replacement = WidgetStateMapper<String>(overwritten);
      expect(replacement.resolve(<WidgetState>{WidgetState.hovered}), 'new');
      expect(
        replacement.resolve(<WidgetState>{WidgetState.pressed}),
        'default',
      );
      expect(replacement, isNot(first));
    },
  );

  test('direct mapper handles no match based on nullability', () {
    const nullable = WidgetStateMapper<String?>(
      <WidgetStatesConstraint, String?>{WidgetState.hovered: 'hover'},
    );
    const required = WidgetStateMapper<String>(<WidgetStatesConstraint, String>{
      WidgetState.hovered: 'hover',
    });
    expect(nullable.resolve(<WidgetState>{WidgetState.hovered}), 'hover');
    expect(nullable.resolve(<WidgetState>{WidgetState.pressed}), isNull);
    expect(
      () => required.resolve(<WidgetState>{WidgetState.pressed}),
      throwsArgumentError,
    );
  });
}

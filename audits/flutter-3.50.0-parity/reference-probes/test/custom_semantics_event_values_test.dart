import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';

class CustomEvent extends SemanticsEvent {
  const CustomEvent() : super('custom');

  @override
  Map<String, Object?> getDataMap() {
    final Map<String, Object?> data = <String, Object?>{
      '\uf000': true,
      '🟧': 1,
    };
    data['🟧'] = <Object?>[
      'word',
      <int, Object?>{4: null},
    ];
    return data;
  }
}

void main() {
  test(
    'custom semantic diagnostics order UTF-16 keys and preserve nested values',
    () {
      const CustomEvent event = CustomEvent();
      expect(
        event.toString(),
        'CustomEvent(🟧: [word, {4: null}], \uf000: true)',
      );
      expect(event.toMap(), <String, Object?>{
        'type': 'custom',
        'data': <String, Object?>{
          '\uf000': true,
          '🟧': <Object?>[
            'word',
            <int, Object?>{4: null},
          ],
        },
      });
    },
  );
}

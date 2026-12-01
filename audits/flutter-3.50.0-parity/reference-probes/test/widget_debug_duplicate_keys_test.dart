import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Duplicate diagnostics honor custom context and input order', () {
    const key = ValueKey('key');
    final repeated = <Widget>[
      const SizedBox(key: key),
      const SizedBox(key: key),
    ];
    final owner = Flex(direction: Axis.vertical, children: repeated);
    expect(
      () => debugChildrenHaveDuplicateKeys(
        owner,
        repeated,
        message: 'Repeated tab.',
      ),
      throwsA(
        isA<FlutterError>().having(
          (error) => error.toStringDeep(),
          'diagnostic',
          startsWith(
            'FlutterError\n   Repeated tab.\n   Flex(direction: vertical,',
          ),
        ),
      ),
    );
    expect(
      debugChildrenHaveDuplicateKeys(owner, const [SizedBox(), SizedBox()]),
      isFalse,
    );

    final many = [
      for (var key = 0; key < 12; key++) SizedBox(key: ValueKey(key)),
      ...repeated,
      const SizedBox(key: ValueKey(0)),
    ];
    expect(
      () => debugItemsHaveDuplicateKeys(many),
      throwsA(
        isA<FlutterError>().having(
          (error) => error.toStringDeep(),
          'diagnostic',
          "FlutterError\n   Duplicate key found: [<'key'>].\n",
        ),
      ),
    );
    expect(
      debugItemsHaveDuplicateKeys(const [SizedBox(), SizedBox()]),
      isFalse,
    );
  });
}

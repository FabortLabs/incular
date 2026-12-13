import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('nested semantics publish each exact parent-relative transform', (
    tester,
  ) async {
    const parentKey = ValueKey<String>('parent node');
    const leafKey = ValueKey<String>('leaf node');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Semantics(
          label: 'Root',
          container: true,
          explicitChildNodes: true,
          child: Center(
            child: Transform.scale(
              scale: 2,
              alignment: Alignment.topLeft,
              child: Semantics(
                key: parentKey,
                label: 'Parent',
                container: true,
                explicitChildNodes: true,
                child: Padding(
                  padding: const EdgeInsets.only(left: 11, top: 13),
                  child: Transform.scale(
                    scale: .5,
                    alignment: Alignment.topLeft,
                    child: Semantics(
                      key: leafKey,
                      label: 'Leaf',
                      child: const SizedBox(width: 40, height: 30),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final parent = tester.getSemantics(find.byKey(parentKey)).toJson();
    final leaf = tester.getSemantics(find.byKey(leafKey)).toJson();
    final leafTransform = leaf['transform']! as List<double>;
    expect(parent['rect'], {
      'left': 0.0,
      'top': 0.0,
      'width': 51.0,
      'height': 43.0,
    });
    expect((parent['transform']! as List<double>)[0], 2.0);
    expect(leaf['rect'], {
      'left': 0.0,
      'top': 0.0,
      'width': 40.0,
      'height': 30.0,
    });
    expect(leafTransform, [.5, 0, 0, 0, 0, .5, 0, 0, 0, 0, 1, 0, 11, 13, 0, 1]);
  });
}

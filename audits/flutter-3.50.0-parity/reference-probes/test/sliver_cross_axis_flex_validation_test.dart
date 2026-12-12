import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('SliverCrossAxisExpanded rejects nonpositive flex at construction', () {
    const child = SliverToBoxAdapter(child: SizedBox(height: 18));
    for (final flex in <int>[0, -1]) {
      expect(
        () => SliverCrossAxisExpanded(flex: flex, sliver: child),
        throwsAssertionError,
      );
    }
    expect(SliverCrossAxisExpanded(flex: 1, sliver: child).flex, 1);
    expect(SliverCrossAxisExpanded(flex: 2, sliver: child).flex, 2);
  });
}

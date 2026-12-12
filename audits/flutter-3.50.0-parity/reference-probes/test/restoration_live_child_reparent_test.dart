// Authored probe: moving a mounted scope also moves an independently live child.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class ScopeSpy extends StatefulWidget {
  const ScopeSpy({required super.key, this.child = const SizedBox.shrink()});

  final Widget child;

  @override
  State<ScopeSpy> createState() => ScopeSpyState();
}

class ScopeSpyState extends State<ScopeSpy> {
  late RestorationBucket bucket;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    bucket = RestorationScope.of(context);
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

Map<Object?, Object?> children(Map<Object?, Object?> raw) =>
    (raw['c'] as Map<Object?, Object?>?) ?? const {};
Map<Object?, Object?> values(Map<Object?, Object?> raw) =>
    (raw['v'] as Map<Object?, Object?>?) ?? const {};
Map<Object?, Object?> child(Map<Object?, Object?> raw, String id) =>
    children(raw)[id]! as Map<Object?, Object?>;

void main() {
  testWidgets(
    'an independently live descendant follows a moved ancestor and disposes there',
    (tester) async {
      final raw = <String, dynamic>{};
      final manager = TestRestorationManager();
      final root = RestorationBucket.root(manager: manager, rawData: raw);
      addTearDown(manager.dispose);
      addTearDown(root.dispose);
      final movingKey = GlobalKey();
      const parentSpy = ValueKey<String>('parent spy');
      const childSpy = ValueKey<String>('child spy');
      const siblingSpy = ValueKey<String>('sibling spy');

      Widget scene({required bool nested, bool live = true}) {
        final moving = RestorationScope(
          key: movingKey,
          restorationId: 'moving-child',
          child: ScopeSpy(
            key: parentSpy,
            child: live
                ? const RestorationScope(
                    restorationId: 'live',
                    child: ScopeSpy(key: childSpy),
                  )
                : const SizedBox.shrink(),
          ),
        );
        return Directionality(
          textDirection: TextDirection.ltr,
          child: UnmanagedRestorationScope(
            bucket: root,
            child: Column(
              children: [
                RestorationScope(
                  restorationId: 'fixed',
                  child: Column(
                    children: [
                      const RestorationScope(
                        restorationId: 'sibling',
                        child: ScopeSpy(key: siblingSpy),
                      ),
                      if (nested) moving,
                    ],
                  ),
                ),
                if (!nested) moving,
              ],
            ),
          ),
        );
      }

      await tester.pumpWidget(scene(nested: true));
      final parentState = tester.state<ScopeSpyState>(find.byKey(parentSpy));
      final childState = tester.state<ScopeSpyState>(find.byKey(childSpy));
      final parentBucket = parentState.bucket;
      final childBucket = childState.bucket;
      final siblingBucket = tester
          .state<ScopeSpyState>(find.byKey(siblingSpy))
          .bucket;
      parentBucket.write('value', 11);
      childBucket.write('value', 22);
      siblingBucket.write('value', 33);
      await tester.pump();
      expect(
        values(
          child(child(child(raw, 'fixed'), 'moving-child'), 'live'),
        )['value'],
        22,
      );

      await tester.pumpWidget(scene(nested: false));
      expect(tester.state(find.byKey(parentSpy)), same(parentState));
      expect(tester.state(find.byKey(childSpy)), same(childState));
      expect(parentState.bucket, same(parentBucket));
      expect(childState.bucket, same(childBucket));
      expect(children(child(raw, 'fixed')), isNot(contains('moving-child')));
      expect(values(child(raw, 'moving-child'))['value'], 11);
      expect(childBucket.read<int>('value'), 22);

      childBucket.write('value', 44);
      await tester.pump();
      expect(values(child(child(raw, 'moving-child'), 'live'))['value'], 44);
      expect(children(child(raw, 'fixed')), isNot(contains('moving-child')));

      await tester.pumpWidget(scene(nested: false, live: false));
      expect(find.byKey(childSpy), findsNothing);
      expect(children(child(raw, 'moving-child')), isNot(contains('live')));
      expect(values(child(raw, 'moving-child'))['value'], 11);
      expect(values(child(child(raw, 'fixed'), 'sibling'))['value'], 33);
      expect(siblingBucket.read<int>('value'), 33);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}

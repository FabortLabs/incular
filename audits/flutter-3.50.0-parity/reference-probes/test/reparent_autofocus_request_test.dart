// Authored probe; this is not counted as an upstream registration.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final mode in [
    'empty_destination',
    'remembered_destination',
    'unchanged_parent',
    'autofocus_disabled_during_move',
  ]) {
    testWidgets('retained autofocus after an inactive attempt: $mode', (tester) async {
      final a = FocusScopeNode();
      final b = FocusScopeNode();
      final aLeaf = FocusNode();
      final bLeaf = FocusNode();
      final moving = FocusNode();
      final key = GlobalKey();
      addTearDown(a.dispose);
      addTearDown(b.dispose);
      for (final node in [aLeaf, bLeaf, moving]) {
        addTearDown(node.dispose);
      }

      Widget scene(int position, {bool autofocus = true}) {
        final retained = Focus(
          key: key,
          focusNode: moving,
          autofocus: autofocus,
          child: const SizedBox.square(dimension: 20),
        );
        return Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: [
              FocusScope(
                node: a,
                child: Column(
                  children: [
                    Focus(focusNode: aLeaf, child: const SizedBox.square(dimension: 20)),
                    if (position == 1) retained,
                  ],
                ),
              ),
              FocusScope(
                node: b,
                child: Column(
                  children: [
                    Focus(focusNode: bLeaf, child: const SizedBox.square(dimension: 20)),
                    if (position == 2) retained,
                  ],
                ),
              ),
            ],
          ),
        );
      }

      await tester.pumpWidget(scene(0));
      if (mode == 'remembered_destination') {
        bLeaf.requestFocus();
        await tester.pump();
        expect(bLeaf.hasPrimaryFocus, isTrue);
      }
      aLeaf.requestFocus();
      await tester.pump();
      expect(aLeaf.hasPrimaryFocus, isTrue);

      await tester.pumpWidget(scene(1));
      final retainedElement = tester.element(find.byKey(key));
      expect(aLeaf.hasPrimaryFocus, isTrue);
      expect(moving.hasFocus, isFalse);

      if (mode == 'unchanged_parent') {
        aLeaf.unfocus();
        await tester.pump();
        expect(a.focusedChild, isNull);
        await tester.pumpWidget(scene(1));
        expect(tester.element(find.byKey(key)), same(retainedElement));
        expect(moving.hasFocus, isFalse);
      } else if (mode == 'autofocus_disabled_during_move') {
        await tester.pumpWidget(scene(2, autofocus: false));
        expect(tester.element(find.byKey(key)), same(retainedElement));
        expect(aLeaf.hasPrimaryFocus, isTrue);
        expect(moving.hasFocus, isFalse);
        expect(b.focusedChild, isNull);
        await tester.pumpWidget(scene(2));
        expect(moving.hasPrimaryFocus, isTrue);
        expect(b.focusedChild, same(moving));
      } else {
        await tester.pumpWidget(scene(2));
        expect(tester.element(find.byKey(key)), same(retainedElement));
        expect(moving.enclosingScope, same(b));
        expect(moving.hasPrimaryFocus, mode == 'empty_destination');
        expect(b.focusedChild, same(mode == 'empty_destination' ? moving : bLeaf));
        expect(aLeaf.hasPrimaryFocus, mode != 'empty_destination');
      }
    });
  }
}

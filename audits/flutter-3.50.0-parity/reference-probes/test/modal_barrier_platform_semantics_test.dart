import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('modal barriers gate semantics but not pointer dismissal', (
    WidgetTester tester,
  ) async {
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    for (final animated in <bool>[false, true]) {
      int taps = 0;
      Future<void> mount({
        required bool dismissible,
        required bool expose,
        required String? label,
      }) async {
        final Widget barrier = animated
            ? AnimatedModalBarrier(
                color: const AlwaysStoppedAnimation<Color?>(Color(0x33FF0000)),
                semanticsLabel: label,
                semanticsOnTapHint: label == null ? null : "Double tap",
                dismissible: dismissible,
                barrierSemanticsDismissible: expose,
                onDismiss: () => taps++,
              )
            : ModalBarrier(
                semanticsLabel: label,
                semanticsOnTapHint: label == null ? null : "Double tap",
                dismissible: dismissible,
                barrierSemanticsDismissible: expose,
                onDismiss: () => taps++,
              );
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.rtl,
            child: Stack(
              children: <Widget>[
                Semantics(label: 'Behind', child: const SizedBox.expand()),
                barrier,
              ],
            ),
          ),
        );
      }

      List<SemanticsData> semantics() {
        final data = <SemanticsData>[];
        bool collect(SemanticsNode node) {
          data.add(node.getSemanticsData());
          node.visitChildren(collect);
          return true;
        }

        collect(
          tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
        );
        expect(data.any((node) => node.label == 'Behind'), isFalse);
        return data;
      }

      for (final platform in TargetPlatform.values) {
        debugDefaultTargetPlatformOverride = platform;
        final bool supported = <TargetPlatform>{
          TargetPlatform.android,
          TargetPlatform.iOS,
          TargetPlatform.macOS,
        }.contains(platform);
        await mount(dismissible: true, expose: true, label: 'Dismiss');
        final nodes = semantics()
            .where((node) => node.label == 'Dismiss')
            .toList();
        expect(
          nodes,
          hasLength(supported ? 1 : 0),
          reason: '$animated $platform',
        );
        if (supported) {
          final SemanticsData node = nodes.single;
          expect(node.hasAction(SemanticsAction.tap), isTrue);
          expect(node.hasAction(SemanticsAction.dismiss), isTrue);
          expect(
            node.flagsCollection.isButton,
            isFalse,
            reason: 'no explicit button role',
          );
          expect(node.textDirection, TextDirection.rtl);
          expect(node.hint, isEmpty);
          final Iterable<CustomSemanticsAction?> hints = node
              .customSemanticsActionIds!
              .map(CustomSemanticsAction.getAction);
          expect(
            hints.any(
              (hint) =>
                  hint?.action == SemanticsAction.tap &&
                  hint?.hint == "Double tap",
            ),
            isTrue,
          );
        }
        final int before = taps;
        await tester.tapAt(const Offset(400, 300));
        expect(taps, before + 1);

        await mount(dismissible: true, expose: false, label: 'Dismiss');
        expect(semantics().any((node) => node.label == 'Dismiss'), isFalse);
        await mount(dismissible: true, expose: true, label: null);
        expect(
          semantics().any((node) => node.hasAction(SemanticsAction.dismiss)),
          isFalse,
        );
        await mount(dismissible: false, expose: true, label: 'Dismiss');
        expect(semantics().any((node) => node.label == 'Dismiss'), isFalse);
      }
    }
  });
}

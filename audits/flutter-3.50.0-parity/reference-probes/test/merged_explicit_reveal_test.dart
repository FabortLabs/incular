import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class RevealCallback extends SingleChildRenderObjectWidget {
  const RevealCallback({this.callback, required super.child});

  final VoidCallback? callback;

  @override
  RenderRevealCallback createRenderObject(BuildContext context) =>
      RenderRevealCallback(callback);

  @override
  void updateRenderObject(
    BuildContext context,
    RenderRevealCallback renderObject,
  ) {
    renderObject.callback = callback;
  }
}

class RenderRevealCallback extends RenderProxyBox {
  RenderRevealCallback(this._callback);

  VoidCallback? _callback;

  set callback(VoidCallback? next) {
    if (next == _callback) {
      return;
    }
    _callback = next;
    markNeedsSemanticsUpdate();
  }

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    if (_callback case final callback?) {
      config.onShowOnScreen = callback;
    }
  }
}

void main() {
  testWidgets(
    'merged explicit show-on-screen uses the nearest active handler',
    (tester) async {
      final handle = tester.ensureSemantics();
      try {
        final owner = tester.binding.pipelineOwner.semanticsOwner!;
        final calls = <int>[];
        int? id;
        for (final (version, blocked, present) in [
          (1, false, true),
          (2, false, true),
          (3, true, true),
          (4, false, false),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: MergeSemantics(
                child: Row(
                  children: [
                    Semantics(
                      label: 'group',
                      child: const SizedBox(width: 25, height: 20),
                    ),
                    Semantics(
                      label: 'custom reveal',
                      blockUserActions: blocked,
                      child: RevealCallback(
                        callback: present ? () => calls.add(version) : null,
                        child: const SizedBox(width: 25, height: 20),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          );
          final node = tester.getSemantics(find.byType(MergeSemantics));
          id ??= node.id;
          expect(node.id, id);
          expect(node.getSemanticsData().label, 'group\ncustom reveal');
          owner.performAction(node.id, SemanticsAction.showOnScreen);
          expect(calls, version == 1 ? [1] : [1, 2]);
        }
      } finally {
        handle.dispose();
      }
    },
  );
}

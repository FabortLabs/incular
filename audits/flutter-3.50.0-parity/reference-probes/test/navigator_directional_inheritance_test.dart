import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _PageWithEdge extends PageRouteBuilder<void> {
  _PageWithEdge({
    required super.settings,
    required super.pageBuilder,
    required this.directionalTraversalEdgeBehavior,
  });

  @override
  final TraversalEdgeBehavior? directionalTraversalEdgeBehavior;
}

void main() {
  testWidgets('Navigator directional policy and route overrides affect real arrows',
      (tester) async {
    for (final (owner, route, wraps) in [
      (TraversalEdgeBehavior.stop, null, false),
      (TraversalEdgeBehavior.closedLoop, null, true),
      (TraversalEdgeBehavior.closedLoop, TraversalEdgeBehavior.stop, false),
      (TraversalEdgeBehavior.stop, TraversalEdgeBehavior.closedLoop, true),
    ]) {
      final top = FocusNode();
      final bottom = FocusNode();
      await tester.pumpWidget(WidgetsApp(
        key: UniqueKey(),
        color: const Color(0xff000000),
        builder: (context, _) => Navigator(
          routeDirectionalTraversalEdgeBehavior: owner,
          onGenerateRoute: (settings) => _PageWithEdge(
            settings: settings,
            directionalTraversalEdgeBehavior: route,
            pageBuilder: (context, _, _) => Column(
              children: [
                Focus(focusNode: top, child: const SizedBox(width: 80, height: 50)),
                Focus(focusNode: bottom, child: const SizedBox(width: 80, height: 50)),
              ],
            ),
          ),
        ),
      ));
      await tester.pumpAndSettle();
      bottom.requestFocus();
      await tester.pump();
      expect(bottom.hasPrimaryFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect(top.hasPrimaryFocus, wraps, reason: '$owner / $route');
      expect(bottom.hasPrimaryFocus, !wraps, reason: '$owner / $route');
      await tester.pumpWidget(const SizedBox.shrink());
      top.dispose();
      bottom.dispose();
    }
  });
}

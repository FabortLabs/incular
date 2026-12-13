import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Ticking extends StatefulWidget {
  const _Ticking({super.key});

  @override
  State<_Ticking> createState() => _TickingState();
}

class _TickingState extends State<_Ticking>
    with SingleTickerProviderStateMixin {
  late final Ticker ticker;

  @override
  void initState() {
    super.initState();
    ticker = createTicker((_) {})..start();
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();

  @override
  void dispose() {
    ticker.dispose();
    super.dispose();
  }
}

void main() {
  for (final dependsOnScope in [false, true]) {
    testWidgets(
      'changing ticker scope with builder dependency=$dependsOnScope',
      (tester) async {
        final builderKey = GlobalKey();
        final tickerKey = GlobalKey<_TickingState>();
        final ticking = _Ticking(key: tickerKey);
        var builds = 0;
        final observed = <bool>[];
        final pureBuilder = Builder(
          key: builderKey,
          builder: (context) {
            builds++;
            if (dependsOnScope) observed.add(TickerMode.of(context));
            return ticking;
          },
        );
        Widget scene(bool enabled, String key) => TickerMode(
          key: ValueKey(key),
          enabled: enabled,
          child: pureBuilder,
        );

        await tester.pumpWidget(scene(true, 'first'));
        final element = builderKey.currentContext;
        final state = tickerKey.currentState!;
        expect(builds, 1);
        expect(state.ticker.muted, false);
        await tester.pumpWidget(scene(false, 'second'));
        expect(builderKey.currentContext, same(element));
        expect(tickerKey.currentState, same(state));
        expect(state.ticker.muted, true);
        expect(builds, dependsOnScope ? 2 : 1);
        await tester.pumpWidget(scene(true, 'second'));
        expect(state.ticker.muted, false);
        expect(builds, dependsOnScope ? 3 : 1);
        expect(observed, dependsOnScope ? [true, false, true] : isEmpty);
      },
    );
  }
}

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _DisposeCallback extends StatefulWidget {
  const _DisposeCallback(this.onDispose);
  final VoidCallback onDispose;

  @override
  State<_DisposeCallback> createState() => _DisposeCallbackState();
}

class _DisposeCallbackState extends State<_DisposeCallback> {
  @override
  Widget build(BuildContext context) => const SizedBox.shrink();

  @override
  void dispose() {
    widget.onDispose();
    super.dispose();
  }
}

void main() {
  testWidgets('child disposal cannot invalidate a still-mounted parent', (
    WidgetTester tester,
  ) async {
    const measure = Key('width');
    late StateSetter parentSetter;
    var childVisible = true;
    var width = 4.0;
    var parentBuilds = 0;
    var ran = 0;
    Object? error;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: StatefulBuilder(
          builder: (context, setState) {
            parentSetter = setState;
            parentBuilds++;
            return Stack(
              children: [
                SizedBox(key: measure, width: width, height: 10),
                if (childVisible)
                  _DisposeCallback(() {
                    try {
                      parentSetter(() {
                        ran++;
                        width = 8;
                      });
                    } catch (caught) {
                      error = caught;
                    }
                  }),
              ],
            );
          },
        ),
      ),
    );
    expect(tester.getSize(find.byKey(measure)), const Size(4, 10));
    parentSetter(() => childVisible = false);
    await tester.pump();
    expect(error, isFlutterError);
    expect(error.toString(), contains('widget tree was locked'));
    expect((ran, width, parentBuilds), (1, 8.0, 2));
    expect(tester.getSize(find.byKey(measure)), const Size(4, 10));
    await tester.pump();
    expect(parentBuilds, 2);
    expect(tester.getSize(find.byKey(measure)), const Size(4, 10));
    parentSetter(() => width = 12);
    await tester.pump();
    expect(parentBuilds, 3);
    expect(tester.getSize(find.byKey(measure)), const Size(12, 10));
  });
}

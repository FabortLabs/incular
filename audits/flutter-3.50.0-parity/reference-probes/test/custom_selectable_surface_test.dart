import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _NoHandles extends TextSelectionControls {
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double lineHeight) =>
      Offset.zero;

  @override
  Size getHandleSize(double lineHeight) => Size.zero;

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double lineHeight, [
    VoidCallback? onTap,
  ]) => const SizedBox.shrink();

  @override
  Widget buildToolbar(
    BuildContext context,
    Rect globalEditableRegion,
    double lineHeight,
    Offset selectionMidpoint,
    List<TextSelectionPoint> endpoints,
    TextSelectionDelegate delegate,
    ValueListenable<ClipboardStatus>? clipboardStatus,
    Offset? lastSecondaryTapDownPosition,
  ) => const SizedBox.shrink();
}

class _Target extends LeafRenderObjectWidget {
  const _Target(this.events);

  final List<SelectionEvent> events;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderTarget(events, SelectionContainer.maybeOf(context));
}

class _RenderTarget extends RenderBox with Selectable, SelectionRegistrant {
  _RenderTarget(this.events, SelectionRegistrar? registrar) {
    this.registrar = registrar;
  }

  final List<SelectionEvent> events;
  final ChangeNotifier _notifier = ChangeNotifier();

  @override
  void performLayout() => size = constraints.biggest;

  @override
  List<Rect> get boundingBoxes => [paintBounds];

  @override
  SelectionResult dispatchSelectionEvent(SelectionEvent event) {
    events.add(event);
    return SelectionResult.end;
  }

  @override
  final SelectionGeometry value = const SelectionGeometry(
    hasContent: true,
    status: SelectionStatus.none,
  );

  @override
  int get contentLength => 1;

  @override
  SelectedContent? getSelectedContent() => null;

  @override
  SelectedContentRange? getSelection() => null;

  @override
  void pushHandleLayers(LayerLink? startHandle, LayerLink? endHandle) {}

  @override
  void addListener(VoidCallback listener) => _notifier.addListener(listener);

  @override
  void removeListener(VoidCallback listener) =>
      _notifier.removeListener(listener);

  @override
  void dispose() {
    registrar = null;
    _notifier.dispose();
    super.dispose();
  }
}

Widget _content(Widget child) => WidgetsApp(
  color: const Color(0xffffffff),
  onGenerateRoute: (_) =>
      PageRouteBuilder<void>(pageBuilder: (_, _, _) => child),
);

void main() {
  testWidgets('A vertical drag scrolls the custom selectable parent', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final events = <SelectionEvent>[];
    await tester.pumpWidget(
      _content(
        SingleChildScrollView(
          controller: controller,
          child: SizedBox(
            height: 1400,
            child: SelectableRegion(
              selectionControls: _NoHandles(),
              child: _Target(events),
            ),
          ),
        ),
      ),
    );
    final drag = await tester.startGesture(const Offset(200, 450));
    addTearDown(drag.removePointer);
    await drag.moveTo(const Offset(200, 340));
    await drag.moveTo(const Offset(200, 180));
    await drag.up();
    await tester.pump();
    expect(controller.offset, greaterThan(100));
    expect(events.every((event) => event is ClearSelectionEvent), isTrue);
  });

  testWidgets(
    'A translated custom selectable receives global edge coordinates',
    (tester) async {
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          Padding(
            padding: const EdgeInsets.all(80),
            child: SelectableRegion(
              selectionControls: _NoHandles(),
              child: _Target(events),
            ),
          ),
        ),
      );
      final mouse = await tester.startGesture(
        const Offset(12, 12),
        kind: PointerDeviceKind.mouse,
      );
      addTearDown(mouse.removePointer);
      await mouse.up();
      expect(events, isEmpty);
      await tester.pump(const Duration(milliseconds: 400));
      const inside = Offset(200, 200);
      await mouse.down(inside);
      await mouse.up();
      expect(events, hasLength(2));
      expect(events.map((event) => event.type), [
        SelectionEventType.startEdgeUpdate,
        SelectionEventType.endEdgeUpdate,
      ]);
      expect(
        events.cast<SelectionEdgeUpdateEvent>().every(
          (event) => event.globalPosition == inside,
        ),
        isTrue,
      );
    },
  );
}

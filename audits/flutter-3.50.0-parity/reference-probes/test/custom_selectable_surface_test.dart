import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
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
  const _Target(this.events, {this.selectOnWord = false});

  final List<SelectionEvent> events;
  final bool selectOnWord;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderTarget(events, SelectionContainer.maybeOf(context), selectOnWord);
}

class _RenderTarget extends RenderBox with Selectable, SelectionRegistrant {
  _RenderTarget(this.events, SelectionRegistrar? registrar, this.selectOnWord) {
    this.registrar = registrar;
  }

  final List<SelectionEvent> events;
  final bool selectOnWord;
  final ChangeNotifier _notifier = ChangeNotifier();
  LayerLink? startHandle;
  LayerLink? endHandle;
  int pendingEdgeReplies = 0;
  bool pendingEndEdgesOnly = false;
  Offset? nextStartPoint;
  bool clearGeometryOnClear = false;
  Rect? selectionRectOverride;
  String? alternatePayload;
  bool answerSelectAll = false;
  SelectionPoint? keyboardStart;
  SelectionPoint? keyboardEnd;
  Offset? nextVerticalEnd;

  @override
  void performLayout() => size = constraints.biggest;

  @override
  List<Rect> get boundingBoxes => [paintBounds];

  @override
  SelectionResult dispatchSelectionEvent(SelectionEvent event) {
    events.add(event);
    if (event is SelectionEdgeUpdateEvent &&
        (!pendingEndEdgesOnly ||
            event.type == SelectionEventType.endEdgeUpdate) &&
        pendingEdgeReplies > 0) {
      pendingEdgeReplies -= 1;
      return SelectionResult.pending;
    }
    if ((selectOnWord && event is SelectWordSelectionEvent) ||
        (answerSelectAll && event is SelectAllSelectionEvent)) {
      value = SelectionGeometry(
        hasContent: true,
        status: SelectionStatus.uncollapsed,
        selectionRects: [
          selectionRectOverride ?? const Rect.fromLTWH(0, 0, 160, 100),
        ],
        startSelectionPoint:
            keyboardStart ??
            const SelectionPoint(
              localPosition: Offset(0, 100),
              lineHeight: 14,
              handleType: TextSelectionHandleType.left,
            ),
        endSelectionPoint:
            keyboardEnd ??
            const SelectionPoint(
              localPosition: Offset(160, 100),
              lineHeight: 14,
              handleType: TextSelectionHandleType.right,
            ),
      );
      _notifier.notifyListeners();
    }
    if (event is ClearSelectionEvent && clearGeometryOnClear) {
      value = const SelectionGeometry(
        hasContent: true,
        status: SelectionStatus.none,
      );
      _notifier.notifyListeners();
    }
    if (event is DirectionallyExtendSelectionEvent &&
        event.isEnd &&
        nextVerticalEnd != null) {
      final replacement = nextVerticalEnd!;
      nextVerticalEnd = null;
      value = value.copyWith(
        endSelectionPoint: SelectionPoint(
          localPosition: replacement,
          lineHeight: 14,
          handleType: TextSelectionHandleType.right,
        ),
      );
      _notifier.notifyListeners();
    }
    final next = nextStartPoint;
    if (event.type == SelectionEventType.startEdgeUpdate && next != null) {
      nextStartPoint = null;
      value = value.copyWith(
        startSelectionPoint: SelectionPoint(
          localPosition: next,
          lineHeight: 14,
          handleType: TextSelectionHandleType.left,
        ),
      );
      markNeedsPaint();
      _notifier.notifyListeners();
    }
    return SelectionResult.end;
  }

  @override
  SelectionGeometry value = const SelectionGeometry(
    hasContent: true,
    status: SelectionStatus.none,
  );

  @override
  int get contentLength => 1;

  @override
  SelectedContent? getSelectedContent() => value.hasSelection
      ? SelectedContent(plainText: alternatePayload ?? 'word')
      : null;

  @override
  SelectedContentRange? getSelection() => null;

  @override
  void pushHandleLayers(LayerLink? startHandle, LayerLink? endHandle) {
    if (this.startHandle != startHandle || this.endHandle != endHandle) {
      this.startHandle = startHandle;
      this.endHandle = endHandle;
      if (attached) markNeedsPaint();
    }
  }

  @override
  bool get alwaysNeedsCompositing => true;

  @override
  void paint(PaintingContext context, Offset offset) {
    for (final (link, point) in [
      (startHandle, value.startSelectionPoint),
      (endHandle, value.endSelectionPoint),
    ]) {
      if (link != null && point != null) {
        context.pushLayer(
          LeaderLayer(link: link, offset: offset + point.localPosition),
          (_, _) {},
          Offset.zero,
        );
      }
    }
  }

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

class _VisibleHandles extends _NoHandles {
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double lineHeight) =>
      type == TextSelectionHandleType.left ? const Offset(22, 0) : Offset.zero;

  @override
  Size getHandleSize(double lineHeight) => const Size(22, 22);

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double lineHeight, [
    VoidCallback? onTap,
  ]) => ColoredBox(
    color: const Color(0xff0b1725),
    key: ValueKey(type),
    child: const SizedBox.square(dimension: 22),
  );
}

class _MenuHandles extends _VisibleHandles with TextSelectionHandleControls {}

Widget _content(Widget child) => WidgetsApp(
  debugShowCheckedModeBanner: false,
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

  testWidgets(
    'The linked handles paint at both custom surface edges after touch hold',
    (tester) async {
      final events = <SelectionEvent>[];
      final alignment = ValueNotifier(Alignment.center);
      addTearDown(alignment.dispose);
      final boundaryKey = GlobalKey();
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundaryKey,
          child: _content(
            ValueListenableBuilder<Alignment>(
              valueListenable: alignment,
              child: SizedBox(
                width: 160,
                height: 100,
                child: SelectableRegion(
                  selectionControls: _VisibleHandles(),
                  child: _Target(events, selectOnWord: true),
                ),
              ),
              builder: (_, value, child) =>
                  Align(alignment: value, child: child),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      final press = await tester.startGesture(const Offset(380, 285));
      addTearDown(press.removePointer);
      await tester.pump(const Duration(milliseconds: 500));
      expect(target.startHandle?.leader, isNotNull);
      expect(target.endHandle?.leader, isNotNull);
      expect(
        find.byKey(const ValueKey(TextSelectionHandleType.left)),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey(TextSelectionHandleType.right)),
        findsNothing,
      );
      await press.up();
      await tester.pumpAndSettle();
      expect(target.startHandle?.leader, isNotNull);
      expect(target.endHandle?.leader, isNotNull);
      expect(
        tester.getTopLeft(
          find.byKey(const ValueKey(TextSelectionHandleType.left)),
        ),
        const Offset(298, 350),
      );
      expect(
        tester.getTopLeft(
          find.byKey(const ValueKey(TextSelectionHandleType.right)),
        ),
        const Offset(480, 350),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );
      final image = (await tester.runAsync(boundary.toImage))!;
      addTearDown(image.dispose);
      expect(
        Size(image.width.toDouble(), image.height.toDouble()),
        const Size(800, 600),
      );
      final bytes = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      for (int y = 0; y < 600; y++) {
        for (int x = 0; x < 800; x++) {
          final isHandle =
              y >= 350 &&
              y < 372 &&
              ((x >= 298 && x < 320) || (x >= 480 && x < 502));
          final offset = (y * 800 + x) * 4;
          final pixel = bytes.getUint32(offset);
          final expected = isHandle ? 0x0b1725ff : 0;
          if (pixel != expected) {
            fail('Unexpected pixel at ($x, $y): ${pixel.toRadixString(16)}');
          }
        }
      }
      final start = target.startHandle;
      final end = target.endHandle;
      alignment.value = const Alignment(0.25, 0.2);
      await tester.pump();
      expect(target.startHandle, same(start));
      expect(target.endHandle, same(end));
      expect(
        tester.getTopLeft(
          find.byKey(const ValueKey(TextSelectionHandleType.left)),
        ),
        const Offset(378, 400),
      );
      expect(
        tester.getTopLeft(
          find.byKey(const ValueKey(TextSelectionHandleType.right)),
        ),
        const Offset(560, 400),
      );
    },
  );
  testWidgets('Expanded handle grips move only their logical endpoint', (
    tester,
  ) async {
    final events = <SelectionEvent>[];
    final regionKey = GlobalKey<SelectableRegionState>();
    await tester.pumpWidget(
      _content(
        Center(
          child: SizedBox(
            width: 160,
            height: 100,
            child: SelectableRegion(
              key: regionKey,
              selectionControls: _VisibleHandles(),
              child: _Target(events, selectOnWord: true),
            ),
          ),
        ),
      ),
    );
    await tester.longPressAt(const Offset(380, 285));
    await tester.pumpAndSettle();
    events.clear();

    Future<TestGesture> dragHandle(
      Offset grip,
      Offset firstMove,
      Offset firstEdge,
      Offset crossingMove, {
      bool overBarrier = false,
    }) async {
      final drag = await tester.startGesture(grip);
      addTearDown(drag.removePointer);
      await tester.pump();
      expect(events, isEmpty, reason: 'press is not an edge sample');
      if (overBarrier) {
        // The unpainted grip is translucent. The route's barrier tap
        // stays in the arena until touch slop, but loses before pan slop.
        await drag.moveBy(const Offset(1, 2));
        expect(events, isEmpty);
        await drag.moveBy(const Offset(26, -2));
        await tester.pump();
        expect(events, isEmpty);
      }
      await drag.moveBy(firstMove);
      expect(
        (events.single as SelectionEdgeUpdateEvent).globalPosition,
        firstEdge,
      );
      events.clear();
      await tester.pump();
      await drag.moveBy(crossingMove);
      expect(events, hasLength(1));
      return drag;
    }

    final start = await dragHandle(
      const Offset(287, 364),
      const Offset(1, 2),
      const Offset(321, 345),
      const Offset(174, 10),
      overBarrier: true,
    );
    final startEvent = events.single as SelectionEdgeUpdateEvent;
    expect(startEvent.type, SelectionEventType.startEdgeUpdate);
    expect(startEvent.globalPosition, const Offset(495, 355));
    expect(startEvent.granularity, TextGranularity.character);
    await start.up();
    await tester.pumpAndSettle();
    events.clear();

    final end = await dragHandle(
      const Offset(492, 364),
      const Offset(-1, -2),
      const Offset(479, 341),
      const Offset(-174, -10),
    );
    final endEvent = events.single as SelectionEdgeUpdateEvent;
    expect(endEvent.type, SelectionEventType.endEdgeUpdate);
    expect(endEvent.globalPosition, const Offset(305, 331));
    expect(endEvent.granularity, TextGranularity.character);
    await end.cancel();
    await tester.pumpAndSettle();
    expect(events, [same(endEvent)]);
  });
  testWidgets('A scaled custom handle uses the follower-local pan delta', (
    tester,
  ) async {
    final events = <SelectionEvent>[];
    await tester.pumpWidget(
      _content(
        Center(
          child: SizedBox(
            width: 160,
            height: 100,
            child: Transform.scale(
              scale: 2,
              alignment: Alignment.topLeft,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.longPressAt(const Offset(380, 300));
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(
        find.byKey(const ValueKey(TextSelectionHandleType.left)),
      ),
      const Offset(276, 450),
    );
    events.clear();
    final drag = await tester.startGesture(const Offset(292, 460));
    addTearDown(drag.removePointer);
    await tester.pump();
    await drag.moveBy(const Offset(8, 4));
    final event = events.single as SelectionEdgeUpdateEvent;
    expect(event.type, SelectionEventType.startEdgeUpdate);
    expect(event.globalPosition, const Offset(324, 445));
    await drag.up();
  });
  testWidgets(
    'A pending custom handle edge follows the newest sample until release',
    (tester) async {
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      final drag = await tester.startGesture(const Offset(306, 360));
      addTearDown(drag.removePointer);
      await tester.pump();
      events.clear();
      target.pendingEdgeReplies = 2;

      List<Offset> updates() {
        expect(
          events.every(
            (event) => event.type == SelectionEventType.startEdgeUpdate,
          ),
          isTrue,
        );
        return events
            .cast<SelectionEdgeUpdateEvent>()
            .map((event) => event.globalPosition)
            .toList();
      }

      await drag.moveBy(const Offset(8, 4));
      expect(updates(), [const Offset(328, 347)]);
      await drag.moveBy(const Offset(2, 6));
      expect(updates(), [const Offset(328, 347)]);
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(updates(), [const Offset(328, 347), const Offset(330, 353)]);
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(updates(), [
        const Offset(328, 347),
        const Offset(330, 353),
        const Offset(330, 353),
      ]);
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(events, hasLength(3));

      target.pendingEdgeReplies = 2;
      await drag.moveBy(const Offset(7, 3));
      expect(updates().last, const Offset(337, 356));
      expect(events, hasLength(4));
      await drag.up();
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(events, hasLength(4));
      expect(target.pendingEdgeReplies, 1);
    },
  );
  testWidgets(
    'A continuous mouse edge retries, but a held word edge does not',
    (tester) async {
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          SelectableRegion(
            selectionControls: _NoHandles(),
            child: _Target(events),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.pendingEndEdgesOnly = true;
      target.pendingEdgeReplies = 2;
      final mouse = await tester.startGesture(
        const Offset(340, 300),
        kind: PointerDeviceKind.mouse,
      );
      addTearDown(mouse.removePointer);
      await mouse.moveTo(const Offset(370, 290));
      List<Offset> ends() => events
          .whereType<SelectionEdgeUpdateEvent>()
          .where((event) => event.type == SelectionEventType.endEdgeUpdate)
          .map((event) => event.globalPosition)
          .toList();
      expect(ends(), [const Offset(370, 290)]);
      await mouse.moveTo(const Offset(390, 280));
      expect(ends(), [const Offset(370, 290)]);
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(ends(), [const Offset(370, 290), const Offset(390, 280)]);
      await mouse.up();
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(ends(), [const Offset(370, 290), const Offset(390, 280)]);

      events.clear();
      target.pendingEdgeReplies = 2;
      final touch = await tester.startGesture(const Offset(340, 300));
      addTearDown(touch.removePointer);
      await tester.pump(const Duration(milliseconds: 500));
      await touch.moveTo(const Offset(370, 290));
      await touch.moveTo(const Offset(390, 280));
      expect(ends(), [const Offset(370, 290), const Offset(390, 280)]);
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(ends(), [const Offset(370, 290), const Offset(390, 280)]);
      await touch.up();
    },
  );
  testWidgets(
    'Custom selection feedback follows actual handle movement',
    (tester) async {
      final feedback = <Object?>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'HapticFeedback.vibrate') {
          feedback.add(call.arguments);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      const click = 'HapticFeedbackType.selectionClick';
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      expect(feedback, [click]);
      feedback.clear();

      final drag = await tester.startGesture(const Offset(306, 360));
      addTearDown(drag.removePointer);
      await tester.pump();
      await drag.moveBy(const Offset(5, 2));
      await tester.pump();
      expect(feedback, isEmpty);
      target.nextStartPoint = const Offset(10, 100);
      await drag.moveBy(const Offset(3, 7));
      await tester.pump();
      final expected = defaultTargetPlatform == TargetPlatform.android
          ? [click]
          : [];
      expect(feedback, expected);
      await drag.moveBy(const Offset(3, 2));
      await drag.up();
      await tester.pumpAndSettle();
      expect(feedback, expected);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );
  testWidgets(
    'Sibling focus clears custom selection but desktop inactivity preserves it',
    (tester) async {
      final events = <SelectionEvent>[];
      final selectionFocus = FocusNode();
      final siblingFocus = FocusNode();
      addTearDown(selectionFocus.dispose);
      addTearDown(siblingFocus.dispose);

      Future<void> lifecycle(AppLifecycleState state) =>
          tester.binding.defaultBinaryMessenger.handlePlatformMessage(
            'flutter/lifecycle',
            const StringCodec().encodeMessage(state.toString()),
            (_) {},
          );

      await tester.pumpWidget(
        _content(
          Stack(
            children: [
              Center(
                child: SizedBox(
                  width: 160,
                  height: 100,
                  child: SelectableRegion(
                    focusNode: selectionFocus,
                    selectionControls: _VisibleHandles(),
                    child: _Target(events, selectOnWord: true),
                  ),
                ),
              ),
              Positioned(
                left: 0,
                top: 0,
                child: Focus(
                  focusNode: siblingFocus,
                  child: const SizedBox.square(dimension: 20),
                ),
              ),
            ],
          ),
        ),
      );
      await lifecycle(AppLifecycleState.resumed);
      addTearDown(() => lifecycle(AppLifecycleState.resumed));
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.clearGeometryOnClear = true;
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      expect(selectionFocus.hasPrimaryFocus, isTrue);
      expect(target.getSelectedContent()?.plainText, 'word');
      events.clear();

      final grip = await tester.startGesture(const Offset(306, 360));
      addTearDown(grip.removePointer);
      await tester.pump();
      target.pendingEdgeReplies = 1;
      await grip.moveBy(const Offset(8, 4));
      expect(events.single.type, SelectionEventType.startEdgeUpdate);
      expect(target.pendingEdgeReplies, 0);
      events.clear();

      // No outside pointer: focus itself clears the participant, even
      // while the old drag has a queued edge.
      siblingFocus.requestFocus();
      await tester.pumpAndSettle();
      expect(siblingFocus.hasPrimaryFocus, isTrue);
      expect(selectionFocus.hasFocus, isFalse);
      expect(events.single, isA<ClearSelectionEvent>());
      expect(target.getSelectedContent(), isNull);
      expect(
        find.byKey(const ValueKey(TextSelectionHandleType.left)),
        findsNothing,
      );
      await grip.up();
      tester.binding.scheduleFrame();
      await tester.pumpAndSettle();
      expect(events.single, isA<ClearSelectionEvent>());

      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      expect(selectionFocus.hasPrimaryFocus, isTrue);
      expect(target.getSelectedContent()?.plainText, 'word');
      events.clear();

      await lifecycle(AppLifecycleState.inactive);
      await tester.pumpAndSettle();
      expect(selectionFocus.hasFocus, isFalse);
      expect(target.getSelectedContent()?.plainText, 'word');
      expect(events, isEmpty);

      await lifecycle(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      expect(selectionFocus.hasPrimaryFocus, isTrue);
      expect(target.getSelectedContent()?.plainText, 'word');
      expect(events, isEmpty);
    },
    variant: const TargetPlatformVariant({TargetPlatform.linux}),
  );
  testWidgets(
    'A second handle waits on iOS but moves in parallel on Android',
    (tester) async {
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      events.clear();

      final start = await tester.startGesture(const Offset(306, 360));
      addTearDown(start.removePointer);
      await tester.pump();
      await start.moveBy(const Offset(10, 2));
      final startEdge = events.single as SelectionEdgeUpdateEvent;
      expect(startEdge.type, SelectionEventType.startEdgeUpdate);
      expect(startEdge.globalPosition, const Offset(330, 345));
      events.clear();

      final end = await tester.startGesture(const Offset(491, 360));
      addTearDown(end.removePointer);
      await tester.pump();
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.pendingEdgeReplies = 1;
      await end.moveBy(const Offset(-7, 4));
      final parallel = defaultTargetPlatform == TargetPlatform.android;
      if (parallel) {
        final endEdge = events.single as SelectionEdgeUpdateEvent;
        expect(endEdge.type, SelectionEventType.endEdgeUpdate);
        expect(endEdge.globalPosition, const Offset(473, 347));
      } else {
        expect(events, isEmpty);
      }
      events.clear();

      await start.up();
      tester.binding.scheduleFrame();
      await tester.pump();
      expect(events, isEmpty);
      target.pendingEdgeReplies = 0;
      await end.moveBy(const Offset(-11, -3));
      final resumed = events.single as SelectionEdgeUpdateEvent;
      expect(resumed.type, SelectionEventType.endEdgeUpdate);
      expect(
        resumed.globalPosition,
        parallel ? const Offset(462, 344) : const Offset(469, 340),
      );
      await end.up();
      await tester.pumpAndSettle();
      expect(events, [same(resumed)]);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );
  testWidgets(
    'Stylus handle motion rebases to a fixed endpoint on each sample',
    (tester) async {
      final events = <SelectionEvent>[];
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      events.clear();
      final pen = await tester.startGesture(
        const Offset(306, 360),
        kind: PointerDeviceKind.stylus,
      );
      addTearDown(pen.removePointer);
      await tester.pump();
      await pen.moveBy(const Offset(8, 2));
      await pen.moveBy(const Offset(11, 3));
      final edges = events.cast<SelectionEdgeUpdateEvent>();
      expect(edges.map((event) => event.type), [
        SelectionEventType.startEdgeUpdate,
        SelectionEventType.startEdgeUpdate,
      ]);
      expect(edges.map((event) => event.globalPosition), [
        const Offset(328, 345),
        const Offset(331, 346),
      ]);
      await pen.up();
    },
  );
  testWidgets(
    'Ordinary selected text follows the two-handle touch policy',
    (tester) async {
      const text = 'How are you?';
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 300,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                child: const Align(
                  alignment: Alignment.topLeft,
                  child: Text(
                    text,
                    style: TextStyle(
                      fontFamily: 'Ahem',
                      fontSize: 20,
                      height: 1,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: find.text(text), matching: find.byType(RichText)),
      );
      const origin = Offset(250, 250);
      await tester.longPressAt(origin + const Offset(110, 10));
      await tester.pumpAndSettle();
      expect(paragraph.selections, [
        const TextSelection(baseOffset: 4, extentOffset: 7),
      ]);

      final start = await tester.startGesture(
        tester.getCenter(
          find.byKey(const ValueKey(TextSelectionHandleType.left)),
        ),
      );
      addTearDown(start.removePointer);
      await tester.pump();
      await start.moveBy(const Offset(-20, 0));
      expect(paragraph.selections, [
        const TextSelection(baseOffset: 3, extentOffset: 7),
      ]);
      final end = await tester.startGesture(
        tester.getCenter(
          find.byKey(const ValueKey(TextSelectionHandleType.right)),
        ),
      );
      addTearDown(end.removePointer);
      await tester.pump();
      await end.moveBy(const Offset(20, 0));
      final parallel = defaultTargetPlatform == TargetPlatform.android;
      expect(paragraph.selections, [
        TextSelection(baseOffset: 3, extentOffset: parallel ? 8 : 7),
      ]);
      await start.up();
      await tester.pump();
      await end.moveBy(const Offset(20, 0));
      expect(paragraph.selections, [
        TextSelection(baseOffset: 3, extentOffset: parallel ? 9 : 8),
      ]);
      await end.up();
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );
  testWidgets(
    'Editable text keeps each handle on its own touch contact',
    (tester) async {
      const text = 'How are you?';
      final controller = TextEditingController(text: text);
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 300,
              child: EditableText(
                controller: controller,
                focusNode: focus,
                showSelectionHandles: true,
                selectionControls: _VisibleHandles(),
                style: const TextStyle(
                  fontFamily: 'Ahem',
                  fontSize: 20,
                  height: 1,
                ),
                cursorColor: const Color(0xff000000),
                backgroundCursorColor: const Color(0xff000000),
              ),
            ),
          ),
        ),
      );
      focus.requestFocus();
      await tester.pumpAndSettle();
      final editor = tester.state<EditableTextState>(find.byType(EditableText));
      editor.userUpdateTextEditingValue(
        controller.value.copyWith(
          selection: const TextSelection(baseOffset: 4, extentOffset: 7),
        ),
        SelectionChangedCause.longPress,
      );
      await tester.pumpAndSettle();
      expect(controller.selection.start, 4);
      expect(controller.selection.end, 7);

      final start = await tester.startGesture(
        tester.getTopRight(
              find.byKey(const ValueKey(TextSelectionHandleType.left)),
            ) +
            const Offset(-2, 5),
      );
      addTearDown(start.removePointer);
      await tester.pump();
      await start.moveBy(const Offset(-20, 0));
      expect(controller.selection.start, 3);
      expect(controller.selection.end, 7);

      final end = await tester.startGesture(
        tester.getTopLeft(
              find.byKey(const ValueKey(TextSelectionHandleType.right)),
            ) +
            const Offset(2, 5),
      );
      addTearDown(end.removePointer);
      await tester.pump();
      await end.moveBy(const Offset(20, 0));
      final parallel = defaultTargetPlatform == TargetPlatform.android;
      expect(controller.selection.start, 3);
      expect(controller.selection.end, parallel ? 8 : 7);
      await start.up();
      await tester.pump();
      await end.moveBy(const Offset(20, 0));
      expect(controller.selection.start, 3);
      expect(controller.selection.end, 9);
      await end.up();
      expect(focus.hasPrimaryFocus, isTrue);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );
  for (final editable in [false, true]) {
    for (final kind in [
      PointerDeviceKind.unknown,
      PointerDeviceKind.invertedStylus,
    ]) {
      testWidgets('Handle device filtering (editable: $editable, $kind)', (
        tester,
      ) async {
        const text = 'How are you?';
        const style = TextStyle(fontFamily: 'Ahem', fontSize: 20, height: 1);
        final controller = TextEditingController(text: text);
        final focus = FocusNode();
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        final feedback = <MethodCall>[];
        final messenger = tester.binding.defaultBinaryMessenger;
        messenger.setMockMethodCallHandler(SystemChannels.platform, (
          call,
        ) async {
          if (call.method == 'HapticFeedback.vibrate') feedback.add(call);
          return null;
        });
        addTearDown(
          () =>
              messenger.setMockMethodCallHandler(SystemChannels.platform, null),
        );
        await tester.pumpWidget(
          _content(
            Center(
              child: SizedBox(
                width: 300,
                height: editable ? null : 100,
                child: editable
                    ? EditableText(
                        controller: controller,
                        focusNode: focus,
                        showSelectionHandles: true,
                        selectionControls: _VisibleHandles(),
                        style: style,
                        cursorColor: const Color(0xff000000),
                        backgroundCursorColor: const Color(0xff000000),
                      )
                    : SelectableRegion(
                        selectionControls: _VisibleHandles(),
                        child: const Align(
                          alignment: Alignment.topLeft,
                          child: Text(text, style: style),
                        ),
                      ),
              ),
            ),
          ),
        );
        late TextSelection Function() getSelection;
        if (editable) {
          focus.requestFocus();
          await tester.pumpAndSettle();
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .userUpdateTextEditingValue(
                controller.value.copyWith(
                  selection: const TextSelection(
                    baseOffset: 4,
                    extentOffset: 7,
                  ),
                ),
                SelectionChangedCause.longPress,
              );
          getSelection = () => controller.selection;
        } else {
          final paragraph = tester.renderObject<RenderParagraph>(
            find.descendant(
              of: find.text(text),
              matching: find.byType(RichText),
            ),
          );
          await tester.longPressAt(const Offset(360, 260));
          getSelection = () => paragraph.selections.single;
        }
        await tester.pumpAndSettle();
        expect(getSelection().start, 4);
        expect(getSelection().end, 7);
        feedback.clear();

        final grip = tester.getTopRight(
          find.byKey(const ValueKey(TextSelectionHandleType.left)),
        );
        final gesture = await tester.startGesture(
          grip + const Offset(-2, 5),
          kind: kind,
        );
        addTearDown(gesture.removePointer);
        await tester.pump();
        await gesture.moveBy(const Offset(-20, 0));
        await gesture.up();
        await tester.pumpAndSettle();
        expect(getSelection().start, kind == PointerDeviceKind.unknown ? 3 : 4);
        expect(getSelection().end, 7);
        expect(feedback, isEmpty);
      });
    }
  }
  testWidgets(
    'A custom handle lens follows live geometry and leaves on cancel',
    (tester) async {
      final events = <SelectionEvent>[];
      ValueNotifier<MagnifierInfo>? lens;
      const lensKey = Key('custom handle lens');
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                selectionControls: _VisibleHandles(),
                magnifierConfiguration: TextMagnifierConfiguration(
                  shouldDisplayHandlesInMagnifier: false,
                  magnifierBuilder: (context, controller, information) {
                    lens = information;
                    return ValueListenableBuilder<MagnifierInfo>(
                      valueListenable: information,
                      builder: (_, info, _) => Positioned(
                        left: info.globalGesturePosition.dx,
                        top: info.globalGesturePosition.dy - 25,
                        child: const SizedBox(
                          key: lensKey,
                          width: 14,
                          height: 12,
                        ),
                      ),
                    );
                  },
                ),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      await tester.longPressAt(const Offset(380, 285));
      await tester.pumpAndSettle();
      expect(find.byKey(lensKey), findsNothing);

      final drag = await tester.startGesture(const Offset(306, 360));
      addTearDown(drag.removePointer);
      await tester.pump();
      expect(find.byKey(lensKey), findsOneWidget);
      const field = Rect.fromLTWH(320, 250, 160, 100);
      expect(lens!.value.globalGesturePosition, const Offset(306, 360));
      expect(lens!.value.fieldBounds, field);
      expect(lens!.value.currentLineBoundaries, field);
      expect(lens!.value.caretRect, const Rect.fromLTWH(320, 336, 0, 14));
      expect(tester.getTopLeft(find.byKey(lensKey)), const Offset(306, 335));

      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.nextStartPoint = const Offset(12, 100);
      await drag.moveBy(const Offset(8, 4));
      await tester.pump();
      expect(lens!.value.globalGesturePosition, const Offset(314, 364));
      expect(lens!.value.caretRect, const Rect.fromLTWH(332, 336, 0, 14));
      expect(tester.getTopLeft(find.byKey(lensKey)), const Offset(314, 339));

      await drag.cancel();
      await tester.pumpAndSettle();
      expect(find.byKey(lensKey), findsNothing);
      expect(target.getSelectedContent()?.plainText, 'word');
    },
  );
  for (final sampleHandles in [false, true]) {
    testWidgets(
      'The magnifier paints on the configured side of the handles ($sampleHandles)',
      (tester) async {
        final events = <SelectionEvent>[];
        final boundaryKey = GlobalKey();
        await tester.pumpWidget(
          RepaintBoundary(
            key: boundaryKey,
            child: _content(
              Center(
                child: SizedBox(
                  width: 160,
                  height: 100,
                  child: SelectableRegion(
                    selectionControls: _VisibleHandles(),
                    magnifierConfiguration: TextMagnifierConfiguration(
                      shouldDisplayHandlesInMagnifier: sampleHandles,
                      magnifierBuilder: (_, _, _) => const Positioned(
                        left: 294,
                        top: 355,
                        width: 18,
                        height: 10,
                        child: ColoredBox(color: Color(0xffd21e5a)),
                      ),
                    ),
                    child: _Target(events, selectOnWord: true),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.longPressAt(const Offset(380, 285));
        await tester.pumpAndSettle();
        final drag = await tester.startGesture(const Offset(306, 360));
        addTearDown(drag.removePointer);
        await tester.pump();
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(boundaryKey),
        );
        Future<List<int>> row() async {
          final image = (await tester.runAsync(boundary.toImage))!;
          try {
            final bytes = (await tester.runAsync(
              () =>
                  image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
            ))!;
            return [
              295,
              305,
              318,
            ].map((x) => bytes.getUint32((357 * 800 + x) * 4)).toList();
          } finally {
            image.dispose();
          }
        }

        const blue = 0x0b1725ff;
        const rose = 0xd21e5aff;
        expect(await row(), [rose, sampleHandles ? rose : blue, blue]);
        await drag.cancel();
        await tester.pumpAndSettle();
        expect(await row(), [0, blue, blue]);
      },
    );
  }
  testWidgets(
    'Custom right click focuses and follows the platform selection policy',
    (tester) async {
      final events = <SelectionEvent>[];
      final focus = FocusNode();
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                focusNode: focus,
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.selectionRectOverride = const Rect.fromLTWH(25, 10, 35, 30);
      Future<void> rightClick(Offset point) async {
        final gesture = await tester.startGesture(
          point,
          kind: PointerDeviceKind.mouse,
          buttons: kSecondaryMouseButton,
        );
        addTearDown(gesture.removePointer);
        await tester.pump();
        await gesture.up();
        await tester.pumpAndSettle();
      }

      final selectsWord =
          defaultTargetPlatform == TargetPlatform.macOS ||
          defaultTargetPlatform == TargetPlatform.iOS;
      await rightClick(const Offset(432, 288));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(
        events.map((event) => event.type),
        selectsWord
            ? [SelectionEventType.selectWord]
            : [
                SelectionEventType.startEdgeUpdate,
                SelectionEventType.endEdgeUpdate,
              ],
      );
      events.clear();

      await tester.longPressAt(const Offset(354, 280));
      await tester.pumpAndSettle();
      events.clear();
      await rightClick(const Offset(355, 281));
      expect(
        events.map((event) => event.type),
        selectsWord ? [SelectionEventType.selectWord] : [],
      );
      events.clear();
      await rightClick(const Offset(380, 281));
      expect(
        events.map((event) => event.type),
        selectsWord
            ? [SelectionEventType.selectWord]
            : [
                SelectionEventType.startEdgeUpdate,
                SelectionEventType.endEdgeUpdate,
              ],
      );
    },
    variant: TargetPlatformVariant.all(),
  );
  testWidgets(
    'A visible custom menu toggles only on the platform secondary route',
    (tester) async {
      final events = <SelectionEvent>[];
      final focus = FocusNode();
      addTearDown(focus.dispose);
      final key = GlobalKey<SelectableRegionState>();
      const menu = ValueKey('custom enabled menu');
      const startHandle = ValueKey(TextSelectionHandleType.left);
      bool readAnchors = false;
      TextSelectionToolbarAnchors? anchors;
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                key: key,
                focusNode: focus,
                selectionControls: _MenuHandles(),
                contextMenuBuilder: (_, region) {
                  if (readAnchors && anchors == null) {
                    anchors = region.contextMenuAnchors;
                  }
                  return const SizedBox.shrink(key: menu);
                },
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.clearGeometryOnClear = true;
      target.selectionRectOverride = const Rect.fromLTWH(25, 10, 35, 30);
      Future<void> rightClick(Offset point) async {
        final gesture = await tester.startGesture(
          point,
          kind: PointerDeviceKind.mouse,
          buttons: kSecondaryMouseButton,
        );
        addTearDown(gesture.removePointer);
        await tester.pump();
        await gesture.up();
        await tester.pumpAndSettle();
      }

      const first = Offset(354, 280);
      const second = Offset(355, 281);
      await tester.longPressAt(first);
      await tester.pumpAndSettle();
      key.currentState!.hideToolbar();
      await tester.pumpAndSettle();
      events.clear();

      final isMac = defaultTargetPlatform == TargetPlatform.macOS;
      await rightClick(first);
      expect(find.byKey(menu), findsOneWidget);
      expect(find.byKey(startHandle), findsOneWidget);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(
        events.map((e) => e.type),
        isMac ? [SelectionEventType.selectWord] : [],
      );
      events.clear();
      await rightClick(isMac ? first : second);
      expect(find.byKey(menu), findsNothing);
      expect(find.byKey(startHandle), findsNothing);
      expect(events, isEmpty);
      expect(target.value.hasSelection, isTrue);
      readAnchors = true;
      await rightClick(second);
      expect(find.byKey(menu), findsOneWidget);
      expect(find.byKey(startHandle), findsOneWidget);
      expect(anchors!.primaryAnchor, second);
      expect(anchors!.secondaryAnchor, isNull);

      final primary = await tester.startGesture(
        first,
        kind: PointerDeviceKind.mouse,
      );
      addTearDown(primary.removePointer);
      await tester.pump();
      await primary.up();
      await tester.pumpAndSettle();
      expect(find.byKey(menu), findsNothing);
      expect(focus.hasPrimaryFocus, isTrue);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.macOS,
    }),
  );
  for (final mapHits in [true, false]) {
    testWidgets(
      'Secondary selection uses painted bounds, transformHitTests=$mapHits',
      (tester) async {
        final events = <SelectionEvent>[];
        await tester.pumpWidget(
          _content(
            Center(
              child: Transform.rotate(
                angle: 0.7853981633974483,
                transformHitTests: mapHits,
                child: SizedBox(
                  width: 160,
                  height: 100,
                  child: SelectableRegion(
                    selectionControls: _VisibleHandles(),
                    child: _Target(events, selectOnWord: true),
                  ),
                ),
              ),
            ),
          ),
        );
        final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
        target.selectionRectOverride = const Rect.fromLTWH(25, 10, 35, 30);
        await tester.longPressAt(const Offset(391, 256));
        await tester.pumpAndSettle();
        expect(target.value.hasSelection, isTrue);
        events.clear();

        Future<void> rightClick(Offset point) async {
          final gesture = await tester.startGesture(
            point,
            kind: PointerDeviceKind.mouse,
            buttons: kSecondaryMouseButton,
          );
          addTearDown(gesture.removePointer);
          await tester.pump();
          await gesture.up();
          await tester.pumpAndSettle();
        }

        // Inside the world bounding box but outside the local rectangle.
        const nearCorner = Offset(411, 270);
        final localRect = target.selectionRectOverride!;
        expect(localRect.contains(target.globalToLocal(nearCorner)), isFalse);
        expect(
          MatrixUtils.transformRect(
            target.getTransformTo(null),
            localRect,
          ).contains(nearCorner),
          isTrue,
        );
        await rightClick(nearCorner);
        expect(events, isEmpty);
        await rightClick(const Offset(430, 270));
        expect(events.map((e) => e.type), [
          SelectionEventType.startEdgeUpdate,
          SelectionEventType.endEdgeUpdate,
        ]);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.linux),
    );
  }
  for (final earlyRelease in [false, true]) {
    testWidgets(
      'A waiting secondary press uses current bounds, early release=$earlyRelease',
      (tester) async {
        final events = <SelectionEvent>[];
        final angle = ValueNotifier<double>(0);
        final key = GlobalKey<SelectableRegionState>();
        const left = ValueKey(TextSelectionHandleType.left);
        addTearDown(angle.dispose);
        await tester.pumpWidget(
          _content(
            GestureDetector(
              onSecondaryTap: () {},
              child: Center(
                child: ValueListenableBuilder<double>(
                  valueListenable: angle,
                  child: SizedBox(
                    width: 160,
                    height: 100,
                    child: SelectableRegion(
                      key: key,
                      selectionControls: _VisibleHandles(),
                      child: _Target(events, selectOnWord: true),
                    ),
                  ),
                  builder: (_, value, child) =>
                      Transform.rotate(angle: value, child: child),
                ),
              ),
            ),
          ),
        );
        final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
        target.selectionRectOverride = const Rect.fromLTWH(25, 10, 35, 30);
        await tester.longPressAt(const Offset(354, 280));
        await tester.pumpAndSettle();
        key.currentState!.hideToolbar();
        await tester.pumpAndSettle();
        expect(find.byKey(left), findsNothing);
        events.clear();

        const at = Offset(411, 270);
        final gesture = await tester.startGesture(
          at,
          kind: PointerDeviceKind.mouse,
          buttons: kSecondaryMouseButton,
        );
        addTearDown(gesture.removePointer);
        await tester.pump(const Duration(milliseconds: 30));
        expect(events, isEmpty, reason: 'the outer recognizer delays tap-down');
        angle.value = 0.7853981633974483;
        await tester.pump(const Duration(milliseconds: 30));
        expect(
          MatrixUtils.transformRect(
            target.getTransformTo(null),
            target.selectionRectOverride!,
          ).contains(at),
          isTrue,
        );
        if (!earlyRelease) {
          await tester.pump(const Duration(milliseconds: 60));
          expect(events, isEmpty);
          expect(find.byKey(left), findsOneWidget);
        }
        await gesture.up();
        await tester.pumpAndSettle();
        expect(events, isEmpty);
        expect(find.byKey(left), findsOneWidget);
        expect(target.value.hasSelection, isTrue);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.linux),
    );
  }
  testWidgets(
    'Copy and Select All use the focused custom selectable',
    (tester) async {
      const payload = '  café 💡\nsecond  ';
      final events = <SelectionEvent>[];
      final writes = <String>[];
      final focus = FocusNode();
      final sibling = FocusNode();
      addTearDown(focus.dispose);
      addTearDown(sibling.dispose);
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          writes.add(
            (call.arguments as Map<dynamic, dynamic>)['text'] as String,
          );
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await tester.pumpWidget(
        _content(
          Stack(
            children: [
              Center(
                child: SizedBox(
                  width: 160,
                  height: 100,
                  child: SelectableRegion(
                    focusNode: focus,
                    selectionControls: _VisibleHandles(),
                    child: _Target(events, selectOnWord: true),
                  ),
                ),
              ),
              Focus(focusNode: sibling, child: const SizedBox.shrink()),
            ],
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.clearGeometryOnClear = true;
      target.answerSelectAll = true;
      target.alternatePayload = payload;
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'flutter/lifecycle',
        const StringCodec().encodeMessage(AppLifecycleState.resumed.toString()),
        (_) {},
      );
      focus.requestFocus();
      await tester.pump();

      final modifier = defaultTargetPlatform == TargetPlatform.macOS
          ? LogicalKeyboardKey.metaLeft
          : LogicalKeyboardKey.controlLeft;
      Future<void> shortcut(LogicalKeyboardKey key) async {
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyEvent(key);
        await tester.sendKeyUpEvent(modifier);
        await tester.pump();
      }

      await shortcut(LogicalKeyboardKey.keyC);
      expect(writes, isEmpty);
      expect(events, isEmpty);

      await shortcut(LogicalKeyboardKey.keyA);
      expect(events.map((event) => event.type), [
        SelectionEventType.clear,
        SelectionEventType.selectAll,
      ]);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(target.value.hasSelection, isTrue);
      expect(
        find.byKey(const ValueKey(TextSelectionHandleType.left)),
        findsNothing,
      );
      events.clear();
      await shortcut(LogicalKeyboardKey.keyC);
      expect(writes, [payload]);
      expect(events, isEmpty);

      sibling.requestFocus();
      await tester.pump();
      expect(events.single.type, SelectionEventType.clear);
      expect(target.value.hasSelection, isFalse);
      await shortcut(LogicalKeyboardKey.keyC);
      expect(writes, [payload]);
      expect(sibling.hasPrimaryFocus, isTrue);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.macOS,
    }),
  );
  testWidgets(
    'Keyboard expansion keeps the same custom boundary through reversal',
    (tester) async {
      final events = <SelectionEvent>[];
      final focus = FocusNode();
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        _content(
          Center(
            child: SizedBox(
              width: 160,
              height: 100,
              child: SelectableRegion(
                focusNode: focus,
                selectionControls: _VisibleHandles(),
                child: _Target(events, selectOnWord: true),
              ),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.answerSelectAll = true;
      target.clearGeometryOnClear = true;
      target.keyboardStart = const SelectionPoint(
        localPosition: Offset(120, 70),
        lineHeight: 14,
        handleType: TextSelectionHandleType.right,
      );
      target.keyboardEnd = const SelectionPoint(
        localPosition: Offset(25, 20),
        lineHeight: 14,
        handleType: TextSelectionHandleType.left,
      );
      focus.requestFocus();
      await tester.pump();

      Future<void> shortcut(
        LogicalKeyboardKey key, {
        bool control = false,
        bool shift = false,
      }) async {
        if (control)
          await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(key);
        if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        if (control)
          await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.pump();
      }

      await shortcut(LogicalKeyboardKey.arrowRight, shift: true);
      expect(events, isEmpty, reason: 'an absent selection cannot extend');
      await shortcut(LogicalKeyboardKey.keyA, control: true);
      events.clear();
      await shortcut(LogicalKeyboardKey.arrowRight, shift: true);
      await shortcut(LogicalKeyboardKey.arrowLeft, shift: true);
      await shortcut(LogicalKeyboardKey.arrowRight);
      await shortcut(LogicalKeyboardKey.arrowRight, shift: true, control: true);
      await shortcut(LogicalKeyboardKey.end, shift: true, control: true);
      expect(events, everyElement(isA<GranularlyExtendSelectionEvent>()));
      expect(
        events.cast<GranularlyExtendSelectionEvent>().map(
          (event) => (event.forward, event.isEnd, event.granularity),
        ),
        [
          (true, false, TextGranularity.character),
          (false, false, TextGranularity.character),
          (true, false, TextGranularity.word),
          (true, false, TextGranularity.document),
        ],
      );
      expect(focus.hasPrimaryFocus, isTrue);

      await shortcut(LogicalKeyboardKey.keyA, control: true);
      events.clear();
      await shortcut(LogicalKeyboardKey.arrowLeft, shift: true);
      final first = events.single as GranularlyExtendSelectionEvent;
      expect(
        (first.forward, first.isEnd, first.granularity),
        (false, true, TextGranularity.character),
      );
    },
    variant: TargetPlatformVariant.only(TargetPlatform.linux),
  );
  testWidgets(
    'Vertical keyboard expansion keeps its local column as the custom surface moves',
    (tester) async {
      final events = <SelectionEvent>[];
      final focus = FocusNode();
      final shift = ValueNotifier<double>(0);
      addTearDown(focus.dispose);
      addTearDown(shift.dispose);
      await tester.pumpWidget(
        _content(
          Center(
            child: ValueListenableBuilder<double>(
              valueListenable: shift,
              child: SizedBox(
                width: 160,
                height: 100,
                child: SelectableRegion(
                  focusNode: focus,
                  selectionControls: _VisibleHandles(),
                  child: _Target(events, selectOnWord: true),
                ),
              ),
              builder: (_, x, child) =>
                  Transform.translate(offset: Offset(x, 0), child: child),
            ),
          ),
        ),
      );
      final target = tester.renderObject<_RenderTarget>(find.byType(_Target));
      target.answerSelectAll = true;
      target.clearGeometryOnClear = true;
      target.keyboardStart = const SelectionPoint(
        localPosition: Offset(25, 20),
        lineHeight: 14,
        handleType: TextSelectionHandleType.left,
      );
      target.keyboardEnd = const SelectionPoint(
        localPosition: Offset(120, 70),
        lineHeight: 14,
        handleType: TextSelectionHandleType.right,
      );
      target.nextVerticalEnd = const Offset(45, 85);
      focus.requestFocus();
      await tester.pump();

      Future<void> shortcut(
        LogicalKeyboardKey key,
        LogicalKeyboardKey modifier,
      ) async {
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyEvent(key);
        await tester.sendKeyUpEvent(modifier);
        await tester.pump();
      }

      await shortcut(LogicalKeyboardKey.keyA, LogicalKeyboardKey.controlLeft);
      events.clear();
      await shortcut(
        LogicalKeyboardKey.arrowDown,
        LogicalKeyboardKey.shiftLeft,
      );
      expect(target.value.endSelectionPoint!.localPosition.dx, 45);
      shift.value = 30;
      await tester.pump();
      await shortcut(
        LogicalKeyboardKey.arrowDown,
        LogicalKeyboardKey.shiftLeft,
      );
      await shortcut(LogicalKeyboardKey.arrowUp, LogicalKeyboardKey.shiftLeft);
      await shortcut(
        LogicalKeyboardKey.arrowLeft,
        LogicalKeyboardKey.shiftLeft,
      );
      await shortcut(
        LogicalKeyboardKey.arrowDown,
        LogicalKeyboardKey.shiftLeft,
      );
      expect(
        events.whereType<DirectionallyExtendSelectionEvent>().map(
          (event) => (event.dx, event.isEnd, event.direction),
        ),
        [
          (440.0, true, SelectionExtendDirection.nextLine),
          (470.0, true, SelectionExtendDirection.nextLine),
          (470.0, true, SelectionExtendDirection.previousLine),
          (395.0, true, SelectionExtendDirection.nextLine),
        ],
      );
      expect(focus.hasPrimaryFocus, isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.linux),
  );
}

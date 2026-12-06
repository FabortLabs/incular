import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'custom selectable toolbar honors status, content and callbacks',
    (WidgetTester tester) async {
      const copy = ContextMenuButtonType.copy;
      const share = ContextMenuButtonType.share;
      const all = ContextMenuButtonType.selectAll;

      void check(
        SelectionStatus status,
        bool hasContent,
        bool includeShare,
        List<ContextMenuButtonType> expected,
      ) {
        final calls = <ContextMenuButtonType>[];
        final items = SelectableRegion.getSelectableButtonItems(
          selectionGeometry: SelectionGeometry(
            status: status,
            hasContent: hasContent,
          ),
          onCopy: () => calls.add(copy),
          onSelectAll: () => calls.add(all),
          onShare: includeShare ? () => calls.add(share) : null,
        );
        expect(calls, isEmpty);
        expect(items.map((item) => item.type), expected);
        for (final item in items) {
          item.onPressed?.call();
        }
        expect(calls, expected);
      }

      check(SelectionStatus.none, false, true, []);
      check(SelectionStatus.none, true, true, [all]);
      check(SelectionStatus.collapsed, true, true, [all]);
      check(SelectionStatus.uncollapsed, true, false, [copy, all]);
      check(SelectionStatus.uncollapsed, true, true, [
        copy,
        if (defaultTargetPlatform == TargetPlatform.android) share,
        all,
      ]);
    },
    variant: TargetPlatformVariant.all(),
  );
}

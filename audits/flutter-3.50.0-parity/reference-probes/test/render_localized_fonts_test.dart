import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const String bone = '骨';
const TextStyle probe = TextStyle(
  fontFamily: 'Incular Locale Probe',
  fontSize: 100,
);
const Locale japanese = Locale('ja');
const Locale chinese = Locale('zh', 'CN');

class TestWidgetsLocalizations
    extends LocalizationsDelegate<WidgetsLocalizations> {
  const TestWidgetsLocalizations();

  @override
  bool isSupported(Locale locale) => true;

  @override
  Future<WidgetsLocalizations> load(Locale locale) =>
      SynchronousFuture<WidgetsLocalizations>(
        const DefaultWidgetsLocalizations(),
      );

  @override
  bool shouldReload(TestWidgetsLocalizations old) => false;
}

void main() {
  setUpAll(() async {
    final loader = FontLoader(probe.fontFamily!)
      ..addFont(
        File('fixtures/LocaleProbe.ttf')
            .readAsBytes()
            .then(ByteData.sublistView),
      );
    await loader.load();
  });

  test(
    'explicit and per-span locales select real localized glyph advances',
    () {
      double width(InlineSpan span) {
        final painter = TextPainter(
          text: span,
          textDirection: TextDirection.ltr,
        )..layout();
        final result = painter.width;
        painter.dispose();
        return result;
      }

      expect(
        width(const TextSpan(text: bone, style: probe)),
        closeTo(60, 0.001),
      );
      expect(
        width(
          TextSpan(
            text: bone,
            style: probe.copyWith(locale: japanese),
          ),
        ),
        closeTo(70, 0.001),
      );
      expect(
        width(
          TextSpan(
            text: bone,
            style: probe.copyWith(locale: chinese),
          ),
        ),
        closeTo(90, 0.001),
      );
      expect(
        width(
          TextSpan(
            style: probe,
            children: <TextSpan>[
              TextSpan(
                text: bone,
                style: const TextStyle(locale: japanese),
              ),
              TextSpan(
                text: bone,
                style: const TextStyle(locale: chinese),
              ),
              const TextSpan(text: bone),
            ],
          ),
        ),
        closeTo(220, 0.001),
      );
    },
  );

  testWidgets(
    'ambient locale affects Text and an explicit locale overrides it',
    (tester) async {
      Widget view(Locale locale, {Locale? override}) => Localizations(
        locale: locale,
        delegates: const <LocalizationsDelegate<dynamic>>[
          TestWidgetsLocalizations(),
        ],
        child: Center(
          child: Text(
            bone,
            textDirection: TextDirection.ltr,
            style: probe,
            locale: override,
          ),
        ),
      );
      await tester.pumpWidget(view(japanese));
      expect(tester.getSize(find.byType(RichText)).width, closeTo(70, 0.001));
      await tester.pumpWidget(view(chinese));
      expect(tester.getSize(find.byType(RichText)).width, closeTo(90, 0.001));
      await tester.pumpWidget(view(chinese, override: japanese));
      expect(tester.getSize(find.byType(RichText)).width, closeTo(70, 0.001));
    },
  );
}

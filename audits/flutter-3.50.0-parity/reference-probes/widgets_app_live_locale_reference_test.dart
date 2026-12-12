import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class ProbeWidgetsLocalizations extends DefaultWidgetsLocalizations {
  const ProbeWidgetsLocalizations(this.locale);
  final Locale locale;

  @override
  TextDirection get textDirection =>
      locale.languageCode == 'ar' ? TextDirection.rtl : TextDirection.ltr;

  @override
  String get copyButtonLabel =>
      locale.languageCode == 'ar' ? 'Copy AR' : 'Copy EN';
}

class ProbeDelegate extends LocalizationsDelegate<WidgetsLocalizations> {
  const ProbeDelegate();

  @override
  bool isSupported(Locale locale) => ['en', 'ar'].contains(locale.languageCode);

  @override
  Future<WidgetsLocalizations> load(Locale locale) =>
      SynchronousFuture<WidgetsLocalizations>(
        ProbeWidgetsLocalizations(locale),
      );

  @override
  bool shouldReload(ProbeDelegate old) => false;
}

void main() {
  testWidgets('ordinary locale preferences update direction and labels', (
    WidgetTester tester,
  ) async {
    const en = Locale('en', 'US');
    const ar = Locale('ar', 'EG');
    const key = ValueKey<String>('anchored');
    late BuildContext context;
    int builds = 0;
    await tester.binding.setSurfaceSize(const Size(110, 110));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        supportedLocales: const [en, ar],
        localizationsDelegates: const [ProbeDelegate()],
        builder: (_, _) => Builder(
          builder: (BuildContext ctx) {
            context = ctx;
            builds++;
            return const Align(
              alignment: AlignmentDirectional.centerStart,
              child: SizedBox(key: key, width: 40, height: 20),
            );
          },
        ),
      ),
    );
    final Element mounted = tester.element(find.byKey(key));

    for (final (
          String language,
          String country,
          Locale expected,
          double x,
          String label,
        )
        in [
          ('en', 'US', en, 0.0, 'Copy EN'),
          ('ar', 'EG', ar, 70.0, 'Copy AR'),
          ('fr', 'CA', en, 0.0, 'Copy EN'),
        ]) {
      await tester.binding.setLocale(language, country);
      await tester.pump();
      expect(Localizations.localeOf(context), expected);
      expect(WidgetsLocalizations.of(context).copyButtonLabel, label);
      expect(tester.getTopLeft(find.byKey(key)), Offset(x, 45));
      expect(identical(tester.element(find.byKey(key)), mounted), true);
    }
    final int unchanged = builds;
    await tester.binding.setLocale('de', 'DE');
    await tester.pump();
    expect(builds, unchanged);
  });
}

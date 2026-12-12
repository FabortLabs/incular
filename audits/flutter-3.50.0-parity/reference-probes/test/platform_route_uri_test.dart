import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('route information preserves URI and derives its legacy location', () {
    const samples = <(String, String, String)>[
      ('http://hostname', 'http://hostname', '/'),
      ('testRouteName', 'testRouteName', 'testRouteName'),
      (
        'http://hostname/a%20b%2Fc?x=1&y=two+words&x=3&empty#frag%20ment',
        'http://hostname/a%20b%2Fc?x=1&y=two+words&x=3&empty#frag%20ment',
        '/a b/c?x=1&x=3&y=two+words&empty#frag ment',
      ),
      ('//hostname/next?x=%2F%2B', '//hostname/next?x=%2F%2B', '/next?x=/+'),
      ('https://EXAMPLE.com/a/../b?unreserved=%7e#', 'https://example.com/b?unreserved=~#', '/b?unreserved=~'),
      ('?key=two%20words', '?key=two%20words', '/?key=two+words'),
      ('../relative?x=1', '../relative?x=1', '../relative?x=1'),
    ];
    for (final (value, uri, location) in samples) {
      final information = RouteInformation(uri: Uri.parse(value));
      expect(information.uri.toString(), uri, reason: value);
      expect(information.location, location, reason: value);
    }
  });
}

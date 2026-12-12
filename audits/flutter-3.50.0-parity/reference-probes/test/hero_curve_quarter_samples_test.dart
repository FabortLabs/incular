import 'dart:convert';

import 'package:flutter/animation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('report the pinned Hero curve variants and their quarter samples', () {
    final curves = <String, Curve>{
      'Linear': Curves.linear,
      'Ease': Curves.ease,
      'LinearToEaseOut': Curves.linearToEaseOut,
      'EaseInOutCubicEmphasized': Curves.easeInOutCubicEmphasized,
      'FastOutSlowIn': Curves.fastOutSlowIn,
    };
    for (final entry in curves.entries) {
      print('HERO_CURVE ${jsonEncode(<Object>[
        entry.key,
        entry.value.toString(),
        for (final t in <double>[0.25, 0.5, 0.75]) entry.value.transform(t),
      ])}');
    }
  });
}

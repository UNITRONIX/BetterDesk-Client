import 'package:flutter_hbb/models/terminal_tool_actions.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm/xterm.dart';

/// Covers the owner both terminal pages render and persist through, including
/// the repeated application that used to hit a `late final` field a second
/// time and throw.
void main() {
  late List<double> applied;

  TerminalFontSize build({
    String persistedValue = '',
    double baseSize = kTerminalFontSizeDefault,
    TerminalStyle Function(double fontSize)? styleBuilder,
  }) =>
      TerminalFontSize(
        baseSize: baseSize,
        persistedValue: persistedValue,
        onChanged: applied.add,
        styleBuilder: styleBuilder,
      );

  setUp(() => applied = <double>[]);

  group('terminal font size owner', () {
    test('starts from the persisted option', () {
      final size = build(persistedValue: '20');

      expect(size.size, 20);
      expect(size.style.fontSize, 20);
      expect(applied, isEmpty);
    });

    test('falls back to the platform base when the option is unset or junk',
        () {
      expect(build(persistedValue: '').size, kTerminalFontSizeDefault);
      expect(build(persistedValue: 'abc').size, kTerminalFontSizeDefault);
      expect(build(persistedValue: 'nan').size, kTerminalFontSizeDefault);
      // The mobile web page starts one step above the xterm default.
      expect(build(baseSize: 14).size, 14);
      expect(build(persistedValue: 'abc', baseSize: 14).size, 14);
      expect(applied, isEmpty);
    });

    test('keeps a junk or out-of-range persisted value inside the range', () {
      expect(build(persistedValue: '200').size, kTerminalFontSizeMax);
      expect(build(persistedValue: '2').size, kTerminalFontSizeMin);
    });

    test('applies a new size and reports it once', () {
      final size = build();

      expect(size.apply(19), isTrue);
      expect(size.size, 19);
      expect(applied, [19]);
    });

    test('ignores a repeat application of the same size', () {
      final size = build(persistedValue: '17');

      expect(size.apply(17), isFalse);
      expect(size.apply(17), isFalse);
      expect(applied, isEmpty);
    });

    test('steps by the zoom increment and clamps at both ends', () {
      final size = build();

      expect(size.zoom(grow: true), isTrue);
      expect(size.zoom(grow: true), isTrue);
      expect(size.size, 17);
      expect(
          build(persistedValue: '${kTerminalFontSizeMax.toInt()}')
              .zoom(grow: true),
          isFalse);
      expect(
          build(persistedValue: '${kTerminalFontSizeMin.toInt()}')
              .zoom(grow: false),
          isFalse);
      expect(applied, [15, 17]);
    });

    test('reset returns to the base and drifts nothing on repeat', () {
      final size = build(baseSize: 14, persistedValue: '22');

      expect(size.reset(), isTrue);
      expect(size.size, 14);
      expect(size.style.fontSize, 14);
      expect(size.reset(), isFalse);
      expect(applied, [14]);
    });

    test('survives the pages applying the size repeatedly', () {
      final size = build();

      for (var round = 0; round < 4; round++) {
        size.zoom(grow: true);
        size.zoom(grow: false);
        size.reset();
      }

      expect(size.size, kTerminalFontSizeDefault);
      expect(applied, [15, 13, 15, 13, 15, 13, 15, 13]);
    });

    test('rebuilds the style only when the size changed', () {
      final built = <TerminalStyle>[];
      final size = build(styleBuilder: (fontSize) {
        final style = TerminalStyle(
          fontFamily: 'monospace',
          fontSize: fontSize,
        );
        built.add(style);
        return style;
      });

      final first = size.style;
      expect(identical(first, size.style), isTrue);
      expect(size.apply(13), isFalse);
      expect(built, hasLength(1));

      size.apply(21);
      expect(size.style.fontSize, 21);
      expect(identical(first, size.style), isFalse);
      expect(size.style, same(size.style));
      expect(built, hasLength(2));
    });
  });
}

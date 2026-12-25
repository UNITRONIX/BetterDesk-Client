import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/terminal_model.dart';
import 'package:flutter_hbb/models/terminal_mouse_handler.dart';
import 'package:flutter_hbb/models/terminal_tool_actions.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm/xterm.dart';

class _FakeFFI implements FFI {
  @override
  String id = 'test-peer';

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _RecordingTerminalModel extends TerminalModel {
  final pasted = <String>[];

  _RecordingTerminalModel() : super(_FakeFFI());

  @override
  Future<void> pasteText(String data) async {
    pasted.add(data);
  }
}

void main() {
  group('terminal font size option', () {
    test('falls back to the base size when unset or malformed', () {
      expect(
        terminalFontSizeFromOption('', fallback: kTerminalFontSizeDefault),
        kTerminalFontSizeDefault,
      );
      expect(
        terminalFontSizeFromOption('abc', fallback: 14),
        14,
      );
      expect(terminalFontSizeFromOption('nan', fallback: 14), 14);
    });

    test('reads a persisted size and keeps it inside the supported range', () {
      expect(terminalFontSizeFromOption('20', fallback: 13), 20);
      expect(
        terminalFontSizeFromOption('2', fallback: 13),
        kTerminalFontSizeMin,
      );
      expect(
        terminalFontSizeFromOption('200', fallback: 13),
        kTerminalFontSizeMax,
      );
    });

    test('steps by the zoom increment and clamps at both ends', () {
      expect(stepTerminalFontSize(13, grow: true), 15);
      expect(stepTerminalFontSize(13, grow: false), 11);
      expect(stepTerminalFontSize(kTerminalFontSizeMax, grow: true),
          kTerminalFontSizeMax);
      expect(stepTerminalFontSize(kTerminalFontSizeMin, grow: false),
          kTerminalFontSizeMin);
    });

    test('stores a whole number for the local option', () {
      expect(terminalFontSizeOptionValue(15), '15');
      expect(terminalFontSizeOptionValue(15.6), '16');
    });
  });

  group('mobile extra-key labels', () {
    test('map to tool actions instead of terminal input', () {
      expect(terminalToolActionFor('Copy'), TerminalToolAction.copy);
      expect(terminalToolActionFor('Paste'), TerminalToolAction.paste);
      expect(terminalToolActionFor('A-'), TerminalToolAction.zoomOut);
      expect(terminalToolActionFor('A+'), TerminalToolAction.zoomIn);
      expect(terminalToolActionFor('Reset'), TerminalToolAction.zoomReset);
    });

    test('leave ordinary keys alone', () {
      expect(terminalToolActionFor('-'), isNull);
      expect(terminalToolActionFor('Ctrl+C'), isNull);
      expect(terminalToolActionFor('PgUp'), isNull);
      expect(terminalToolActionFor('A'), isNull);
    });
  });

  group('runTerminalToolAction', () {
    late _RecordingTerminalModel model;
    late List<double> fontSizes;
    late TerminalFontSize fontSize;

    setUp(() {
      model = _RecordingTerminalModel();
      fontSizes = <double>[];
      fontSize = TerminalFontSize(
        baseSize: 13,
        persistedValue: '13',
        onChanged: fontSizes.add,
      );
    });

    tearDown(() => model.dispose());

    Future<void> run(TerminalToolAction action) => runTerminalToolAction(
          action,
          model: model,
          fontSize: fontSize,
        );

    test('Copy writes the selection to the system clipboard', () async {
      final written = <String>[];
      TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          written.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(() => TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, null));

      model.terminal.write('copy me\r\n');
      model.terminalController.setSelection(
        model.terminal.buffer.createAnchor(0, 0),
        model.terminal.buffer.createAnchor(model.terminal.viewWidth, 0),
      );
      await run(TerminalToolAction.copy);

      expect(written, ['copy me']);
    });

    test('Copy without a selection leaves the clipboard untouched', () async {
      final written = <String>[];
      TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          written.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(() => TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, null));

      await run(TerminalToolAction.copy);

      expect(written, isEmpty);
    });

    test('Paste sends the clipboard through the paste payload path', () async {
      TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.getData') return {'text': 'pasted'};
        return null;
      });
      addTearDown(() => TestWidgetsFlutterBinding.ensureInitialized()
          .defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, null));

      await run(TerminalToolAction.paste);

      expect(model.pasted, ['pasted']);
    });

    test('Select All covers the whole buffer', () async {
      model.terminal.write('one\r\ntwo\r\n');
      await run(TerminalToolAction.selectAll);

      final selection = model.terminalController.selection!;
      expect(selection.isCollapsed, isFalse);
      expect(model.terminal.buffer.getText(selection), contains('two'));
    });

    test('Clear empties the local view and types nothing into the peer',
        () async {
      model.terminal
          .write(List.generate(40, (index) => 'row $index').join('\r\n'));
      model.terminalController.setSelection(
        model.terminal.buffer.createAnchor(0, 0),
        model.terminal.buffer.createAnchor(4, 0),
      );
      expect(
        model.terminal.buffer.height,
        greaterThan(model.terminal.viewHeight),
      );

      await run(TerminalToolAction.clear);

      expect(model.terminal.buffer.height, model.terminal.viewHeight);
      expect(model.terminalController.selection, isNull);
      expect(model.debugBufferedInputCount, 0);

      await run(TerminalToolAction.selectAll);
      expect(
        model.terminal.buffer
            .getText(model.terminalController.selection!)
            .trim(),
        isEmpty,
      );
    });

    test('zoom entries step the shared size and reset restores the base',
        () async {
      await run(TerminalToolAction.zoomIn);
      await run(TerminalToolAction.zoomOut);
      fontSize.apply(21);
      await run(TerminalToolAction.zoomReset);

      expect(fontSizes, [15, 13, 21, 13]);
      expect(fontSize.size, 13);
    });
  });

  testWidgets('the desktop terminal applies the requested text style',
      (tester) async {
    final terminal = Terminal();
    final controller = TerminalController();
    addTearDown(controller.dispose);

    await tester.pumpWidget(MaterialApp(
      home: SizedBox(
        width: 400,
        height: 120,
        child: TerminalMouseInteraction(
          terminal,
          controller: controller,
          textStyle: const TerminalStyle(fontSize: 20),
        ),
      ),
    ));

    final view = tester.state<TerminalViewState>(find.byType(TerminalView));
    expect(view.widget.textStyle.fontSize, 20);
    expect(view.renderTerminal.lineHeight, greaterThan(20));
  });
}

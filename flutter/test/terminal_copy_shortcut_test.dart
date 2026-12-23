import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/models/terminal_copy_shortcut.dart';
import 'package:flutter_hbb/models/terminal_mouse_handler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm/xterm.dart';

const _terminalSize = Size(400, 120);

Widget _harness(Terminal terminal, TerminalController controller) =>
    MaterialApp(
      home: Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: _terminalSize.width,
          height: _terminalSize.height,
          child: TerminalMouseInteraction(
            terminal,
            controller: controller,
          ),
        ),
      ),
    );

/// Records clipboard writes and serves clipboard reads for the platform channel.
class _ClipboardStub {
  final written = <String>[];
  String? readText;

  Future<Object?> handle(MethodCall call) async {
    switch (call.method) {
      case 'Clipboard.setData':
        written.add((call.arguments as Map)['text'] as String);
        return null;
      case 'Clipboard.getData':
        return readText == null ? null : {'text': readText};
    }
    return null;
  }
}

void _selectFirstLine(Terminal terminal, TerminalController controller) {
  controller.setSelection(
    terminal.buffer.createAnchor(0, 0),
    terminal.buffer.createAnchor(terminal.viewWidth, 0),
  );
}

Future<void> _focusTerminal(WidgetTester tester) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: Offset.zero);
  addTearDown(mouse.removePointer);
  await mouse.down(Offset.zero);
  await mouse.up();
  await tester.pump(kDoubleTapTimeout);
}

void main() {
  late Terminal terminal;
  late List<String> output;
  late _ClipboardStub clipboard;

  setUp(() {
    output = <String>[];
    clipboard = _ClipboardStub();
    terminal = Terminal(mouseHandler: const WheelButtonFixMouseHandler())
      ..onOutput = output.add;
  });

  Future<void> pumpTerminal(
      WidgetTester tester, TerminalController controller) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      clipboard.handle,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await tester.pumpWidget(_harness(terminal, controller));
    await _focusTerminal(tester);
    output.clear();
  }

  Future<void> pressCtrlC(WidgetTester tester) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
  }

  testWidgets('Windows Ctrl+C copies the selection instead of SIGINT',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    final controller = TerminalController();
    addTearDown(controller.dispose);
    try {
      terminal.write('hello world\r\n');
      await pumpTerminal(tester, controller);
      _selectFirstLine(terminal, controller);
      await pressCtrlC(tester);

      expect(clipboard.written, ['hello world']);
      expect(output, isEmpty);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('Windows Ctrl+C without a selection still sends SIGINT',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    final controller = TerminalController();
    addTearDown(controller.dispose);
    try {
      terminal.write('hello world\r\n');
      await pumpTerminal(tester, controller);
      await pressCtrlC(tester);

      expect(clipboard.written, isEmpty);
      expect(output, ['\x03']);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('Linux Ctrl+C never copies the selection', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    final controller = TerminalController();
    addTearDown(controller.dispose);
    try {
      terminal.write('hello world\r\n');
      await pumpTerminal(tester, controller);
      _selectFirstLine(terminal, controller);
      await pressCtrlC(tester);

      expect(clipboard.written, isEmpty);
      expect(output, ['\x03']);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('Windows Ctrl+V pastes the clipboard', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    final controller = TerminalController();
    addTearDown(controller.dispose);
    try {
      clipboard.readText = 'clipboard';
      await pumpTerminal(tester, controller);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pump();

      expect(output, ['clipboard']);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  test('terminalSelectedText ignores a collapsed selection', () {
    final controller = TerminalController();
    addTearDown(controller.dispose);
    terminal.write('hello world\r\n');

    expect(terminalSelectedText(terminal, controller), isNull);

    controller.setSelection(
      terminal.buffer.createAnchor(2, 0),
      terminal.buffer.createAnchor(2, 0),
    );
    expect(terminalSelectedText(terminal, controller), isNull);

    controller.setSelection(
      terminal.buffer.createAnchor(0, 0),
      terminal.buffer.createAnchor(5, 0),
    );
    expect(terminalSelectedText(terminal, controller), 'hello');
  });
}

import 'package:desktop_multi_window/desktop_multi_window.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/mobile/widgets/dialog.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/utils/multi_window_manager.dart';
import 'package:get/get.dart';

/// Standalone Support Agent pairing window (host + short code).
///
/// Kept as its own OS window so the incoming-only home stays compact while this
/// dialog remains readable and freely resizable.
class SupportPairingPage extends StatefulWidget {
  final Map<String, dynamic> params;

  const SupportPairingPage({Key? key, required this.params}) : super(key: key);

  @override
  State<SupportPairingPage> createState() => _SupportPairingPageState();
}

class _SupportPairingPageState extends State<SupportPairingPage> {
  final _hostCtrl = TextEditingController();
  final _codeCtrl = TextEditingController();
  var _busy = false;
  var _statusText = '';
  var _statusIsError = false;

  int get _windowId {
    final raw = widget.params['windowId'];
    if (raw is int) return raw;
    return int.tryParse('$raw') ?? 0;
  }

  @override
  void initState() {
    super.initState();
    rustDeskWinManager.setMethodHandler((call, fromWindowId) async {
      if (call.method == 'onDestroy') {
        await _closeWindow();
      } else if (call.method == kWindowActionRebuild) {
        reloadCurrentWindow();
      }
    });
  }

  @override
  void dispose() {
    _hostCtrl.dispose();
    _codeCtrl.dispose();
    super.dispose();
  }

  Future<void> _closeWindow() async {
    try {
      final wc = WindowController.fromWindowId(_windowId);
      await wc.setPreventClose(false);
      await wc.close();
    } catch (e) {
      debugPrint('support pairing close failed: $e');
    }
    rustDeskWinManager.unregisterActiveWindow(_windowId);
  }

  Future<void> _submit() async {
    final host = _hostCtrl.text.trim();
    final code = _codeCtrl.text.trim();
    if (host.isEmpty || code.isEmpty) {
      setState(() {
        _statusIsError = true;
        _statusText = translate('Enter the server address and the code');
      });
      return;
    }
    setState(() {
      _busy = true;
      _statusIsError = false;
      _statusText = translate('Connecting...');
    });
    try {
      final result = await redeemPairingCode(host, code);
      if (result['ok'] != true) {
        final key = result['error_key'] as String? ?? '';
        setState(() {
          _busy = false;
          _statusIsError = true;
          _statusText = key.isEmpty
              ? translate('Could not pair with the server')
              : translate(pairingErrorText(key));
        });
        return;
      }
      if (result['insecure'] == true) {
        showToast(translate(
            'Connected over plain HTTP. Enable HTTPS on the server.'));
      }
      final enrollment =
          ((result['enrollment_status'] as String?) ?? '').toLowerCase();
      setState(() {
        _busy = false;
        _statusIsError = enrollment == 'rejected';
        _statusText = pairingSuccessText(result);
      });
      try {
        await DesktopMultiWindow.invokeMethod(
            kMainWindowId, kWindowEventSupportPairingDone, '');
      } catch (e) {
        debugPrint('notify main of pairing done failed: $e');
      }
      // Pending stays visible a bit longer so the user sees Approve is required.
      final delayMs = enrollment == 'pending' ? 1400 : 600;
      await Future.delayed(Duration(milliseconds: delayMs));
      await _closeWindow();
    } catch (e) {
      debugPrint('support pairing failed: $e');
      setState(() {
        _busy = false;
        _statusIsError = true;
        _statusText = translate('Could not pair with the server');
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      backgroundColor: theme.scaffoldBackgroundColor,
      body: Column(
        children: [
          _titleBar(context),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(20, 8, 20, 16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    translate(
                        'Type the server address and the 6-character code shown in the BetterDesk console.'),
                    style: const TextStyle(fontSize: 13),
                  ),
                  const SizedBox(height: 16),
                  TextField(
                    controller: _hostCtrl,
                    autofocus: true,
                    enabled: !_busy,
                    keyboardType: TextInputType.url,
                    decoration: InputDecoration(
                      labelText: translate('Server address'),
                      hintText: translate(
                          'Enter the server address, for example desk.example.com or 192.168.1.10'),
                      border: const OutlineInputBorder(),
                    ),
                  ),
                  const SizedBox(height: 12),
                  TextField(
                    controller: _codeCtrl,
                    // Panel may show "YGY-2QJ"; Rust strips dashes before validating.
                    maxLength: 16,
                    enabled: !_busy,
                    textCapitalization: TextCapitalization.characters,
                    autocorrect: false,
                    enableSuggestions: false,
                    decoration: InputDecoration(
                      labelText: translate('Pairing code'),
                      counterText: '',
                      border: const OutlineInputBorder(),
                    ),
                    onSubmitted: (_) {
                      if (!_busy) _submit();
                    },
                  ),
                  if (_statusText.isNotEmpty) ...[
                    const SizedBox(height: 10),
                    Row(
                      children: [
                        if (_busy)
                          const Padding(
                            padding: EdgeInsets.only(right: 8),
                            child: SizedBox(
                              width: 14,
                              height: 14,
                              child: CircularProgressIndicator(strokeWidth: 2),
                            ),
                          ),
                        Expanded(
                          child: Text(
                            _statusText,
                            style: TextStyle(
                              fontSize: 12,
                              color: _statusIsError ? Colors.redAccent : null,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                  const Spacer(),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.end,
                    children: [
                      TextButton(
                        onPressed: _busy ? null : _closeWindow,
                        child: Text(translate('Cancel')),
                      ),
                      const SizedBox(width: 8),
                      ElevatedButton(
                        onPressed: _busy ? null : _submit,
                        child: Text(translate('Connect')),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _titleBar(BuildContext context) {
    return SizedBox(
      height: kDesktopRemoteTabBarHeight,
      child: Row(
        children: [
          const SizedBox(width: 12),
          Expanded(
            child: Text(
              translate('Connect with a code'),
              style: Theme.of(context).textTheme.titleSmall,
            ),
          ),
          IconButton(
            tooltip: translate('Close'),
            onPressed: _busy ? null : _closeWindow,
            icon: const Icon(Icons.close, size: 18),
          ),
        ],
      ),
    ).paddingOnly(left: isMacOS ? 78 : 0);
  }
}

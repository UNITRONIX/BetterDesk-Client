import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/user_model.dart';
import 'package:get/get.dart';

const String kServerProfileDefaultKey = '';
const String kServerProfileManageKey = '__manage__';

class ServerProfileEntry {
  final String name;
  final String host;
  final String key;
  final String api;
  final String relay;

  ServerProfileEntry(
      {required this.name,
      this.host = '',
      this.key = '',
      this.api = '',
      this.relay = ''});

  factory ServerProfileEntry.fromJson(Map<String, dynamic> json) =>
      ServerProfileEntry(
        name: (json['name'] ?? '').toString(),
        host: (json['host'] ?? '').toString(),
        key: (json['key'] ?? '').toString(),
        api: (json['api'] ?? '').toString(),
        relay: (json['relay'] ?? '').toString(),
      );

  Map<String, dynamic> toJson() =>
      {'name': name, 'host': host, 'key': key, 'api': api, 'relay': relay};
}

class ServerProfilesState {
  final List<ServerProfileEntry> profiles;
  final String active;
  final bool ok;
  final String error;

  ServerProfilesState(
      {required this.profiles,
      required this.active,
      this.ok = true,
      this.error = ''});
}

ServerProfilesState _parseProfilesResult(dynamic result) {
  if (result is Map<String, dynamic> && result['ok'] == true) {
    final profiles = <ServerProfileEntry>[];
    final list = result['profiles'];
    if (list is List) {
      for (final e in list.whereType<Map<String, dynamic>>()) {
        profiles.add(ServerProfileEntry.fromJson(e));
      }
    }
    return ServerProfilesState(
        profiles: profiles, active: (result['active'] ?? '').toString());
  }
  final error = result is Map<String, dynamic>
      ? (result['error'] ?? '').toString()
      : '';
  return ServerProfilesState(
      profiles: [], active: '', ok: false, error: error);
}

Future<ServerProfilesState> loadServerProfiles() async {
  try {
    final raw = await bind.mainGetCommon(key: 'server-profile-list');
    return _parseProfilesResult(jsonDecode(raw));
  } catch (e) {
    debugPrint('loadServerProfiles failed: $e');
    return ServerProfilesState(profiles: [], active: '', ok: false);
  }
}

Future<ServerProfilesState> runServerProfileCommand(
    Map<String, dynamic> command) async {
  try {
    // The mutation runs on the setter surface; the getter only pops its result.
    await bind.mainSetCommon(
        key: 'server-profile-exec', value: jsonEncode(command));
    final raw = await bind.mainGetCommon(key: 'server-profile-result');
    return _parseProfilesResult(jsonDecode(raw));
  } catch (e) {
    debugPrint('runServerProfileCommand failed: $e');
    return ServerProfilesState(profiles: [], active: '', ok: false);
  }
}

Future<bool> _hasActiveSessions() async =>
    await bind.mainGetCommon(key: 'server-profile-has-active-sessions') ==
    'true';

/// Mirrors `setServerConfig()` in the server settings dialog: the logout against
/// the old API server must finish before the models are refreshed.
Future<void> _logoutIfApiServerChanged(String oldApiServer) async {
  final newApiServer = await bind.mainGetApiServer();
  if (oldApiServer.isNotEmpty &&
      oldApiServer != newApiServer &&
      gFFI.userModel.isLogin) {
    await gFFI.userModel.logOut(apiServer: oldApiServer);
  }
}

String _commandErrorMessage(ServerProfilesState state, String fallbackKey) {
  // Raw Rust diagnostics are internal text; keep them out of the UI.
  if (state.error.isNotEmpty) {
    debugPrint('server profile command failed: ${state.error}');
  }
  return translate(fallbackKey);
}

Future<bool> _confirmEndSessionsAndSwitch() async {
  // The dialog future completes with the close() result; dismissal (mask,
  // back, teardown) yields null, which counts as cancel.
  final result = await gFFI.dialogManager.show<bool>((setState, close, context) {
    return CustomAlertDialog(
      title: Text(translate('Switch server profile')),
      content: Text(
          translate('Switching servers will end the current connection. Continue?')),
      actions: [
        dialogButton('Cancel', onPressed: () => close(false), isOutline: true),
        dialogButton('OK', onPressed: () => close(true)),
      ],
      onCancel: () => close(false),
    );
  });
  return result == true;
}

/// Mirrors `setServerConfig()` (common.dart:3625): each non-empty host is
/// probed with `mainTestIfValidServer`, whose return value is a translation
/// key ("" = reachable). Shows the busy dialog while probing.
Future<bool> _testProfileServers(ServerProfileEntry profile) async {
  final tag = gFFI.dialogManager.showLoading(translate('Waiting'));
  String err = '';
  if (profile.host.isNotEmpty) {
    err = translate(await bind.mainTestIfValidServer(
        server: profile.host, testWithProxy: true));
  }
  if (err.isEmpty && profile.relay.isNotEmpty) {
    err = translate(await bind.mainTestIfValidServer(
        server: profile.relay, testWithProxy: true));
  }
  gFFI.dialogManager.dismissByTag(tag);
  if (err.isNotEmpty) {
    showToast(err);
    return false;
  }
  return true;
}

/// Switches to [name] (empty = built-in default server). Confirms first when
/// outgoing sessions are active; the apply closes them via the existing
/// session-close path, logs out of a changed API server, then refreshes the
/// address book like the server settings dialog does.
Future<bool> switchServerProfile(String name) async {
  // Reachability first: a typo'd host must not be written to the live options
  // (and end sessions) without the dialog-style error (spec: apply-time check).
  if (name.isNotEmpty) {
    ServerProfileEntry? profile;
    for (final p in (await loadServerProfiles()).profiles) {
      if (p.name == name) {
        profile = p;
        break;
      }
    }
    if (profile == null) {
      showToast(translate('Could not switch server profile'));
      return false;
    }
    if (!await _testProfileServers(profile)) {
      return false;
    }
  }
  if (await _hasActiveSessions() && !await _confirmEndSessionsAndSwitch()) {
    return false;
  }
  final oldApiServer = await bind.mainGetApiServer();
  final result = await runServerProfileCommand({'op': 'apply', 'name': name});
  if (!result.ok) {
    showToast(_commandErrorMessage(result, 'Could not switch server profile'));
    return false;
  }
  await _logoutIfApiServerChanged(oldApiServer);
  unawaited(UserModel.updateOtherModels());
  showToast(translate('Successful'));
  return true;
}

/// Compact dropdown next to the home menu avatar: saved server profiles +
/// manage entry. Hidden when the ID server option is locked by policy.
class ServerProfilesButton extends StatelessWidget {
  const ServerProfilesButton({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    if (isOptionFixed('custom-rendezvous-server')) {
      return const Offstage();
    }
    final textColor = Theme.of(context).textTheme.titleLarge?.color;
    RxBool hover = false.obs;
    // Builder keeps a stable context for anchoring the menu; a GlobalKey made
    // here would be rebuilt away on every parent rebuild.
    return Builder(
      builder: (buttonContext) => InkWell(
        onTap: () => _openMenu(buttonContext),
        child: Tooltip(
          message: translate('Server profiles'),
          child: Obx(
            () => CircleAvatar(
              radius: 15,
              backgroundColor: hover.value
                  ? Theme.of(context).scaffoldBackgroundColor
                  : Theme.of(context).colorScheme.background,
              child: Icon(
                Icons.dns_outlined,
                size: 20,
                color: hover.value ? textColor : textColor?.withOpacity(0.5),
              ),
            ),
          ),
        ),
        onHover: (value) => hover.value = value,
      ),
    );
  }

  Future<void> _openMenu(BuildContext context) async {
    // Capture the anchor box synchronously before any await.
    final box = context.findRenderObject();
    final state = await loadServerProfiles();
    if (!state.ok) {
      showToast(
          _commandErrorMessage(state, 'Could not update server profiles'));
    }
    if (box is! RenderBox || !box.hasSize) return;
    final position = box.localToGlobal(Offset.zero);
    final size = box.size;
    final selected = await showMenu<String>(
      context: context,
      position: RelativeRect.fromLTRB(
          position.dx, position.dy + size.height, position.dx + size.width, position.dy),
      items: [
        PopupMenuItem<String>(
          value: kServerProfileDefaultKey,
          child: _menuEntry(translate('Default server (built-in)'),
              state.active == kServerProfileDefaultKey),
        ),
        for (final profile in state.profiles)
          PopupMenuItem<String>(
            value: profile.name,
            child: _menuEntry(profile.name, state.active == profile.name),
          ),
        const PopupMenuDivider(),
        PopupMenuItem<String>(
          value: kServerProfileManageKey,
          child: _menuEntry(translate('Manage server profiles…'), false),
        ),
      ],
    );
    if (selected == null) return;
    if (selected == kServerProfileManageKey) {
      // The dialog manager shows asynchronously; nothing to await here.
      showManageServerProfilesDialog();
      return;
    }
    if (selected == state.active) return;
    await switchServerProfile(selected);
  }

  Widget _menuEntry(String label, bool isActive) {
    return SizedBox(
      width: 220,
      child: Row(
        children: [
          SizedBox(
            width: 24,
            child: isActive ? const Icon(Icons.check, size: 18) : null,
          ),
          Flexible(
            child: Text(label, overflow: TextOverflow.ellipsis),
          ),
        ],
      ),
    );
  }
}

void showManageServerProfilesDialog() {
  gFFI.dialogManager.show((setState, close, context) {
    var state = ServerProfilesState(profiles: [], active: '');
    var loaded = false;
    var loading = false;
    var editing = false;
    var editingExisting = false;
    var msg = '';
    final formKey = GlobalKey<FormState>();
    final nameCtrl = TextEditingController();
    final idCtrl = TextEditingController();
    final relayCtrl = TextEditingController();
    final apiCtrl = TextEditingController();
    final keyCtrl = TextEditingController();

    void openForm({ServerProfileEntry? profile}) {
      nameCtrl.text = profile?.name ?? '';
      idCtrl.text = profile?.host ?? '';
      relayCtrl.text = profile?.relay ?? '';
      apiCtrl.text = profile?.api ?? '';
      keyCtrl.text = profile?.key ?? '';
      setState(() {
        msg = '';
        editing = true;
        editingExisting = profile != null;
      });
    }

    if (!loaded && !loading) {
      loading = true;
      loadServerProfiles().then((s) {
        state = s;
        loaded = true;
        loading = false;
        setState(() {});
      });
    }

    Future<void> saveProfile() async {
      if (!(formKey.currentState?.validate() ?? false)) return;
      String removeEndSlash(String input) {
        input = input.trim();
        while (input.endsWith('/')) {
          input = input.substring(0, input.length - 1);
        }
        return input;
      }

      final entry = ServerProfileEntry(
        name: nameCtrl.text.trim(),
        host: removeEndSlash(idCtrl.text),
        relay: removeEndSlash(relayCtrl.text),
        api: removeEndSlash(apiCtrl.text),
        key: keyCtrl.text.trim(),
      );
      // Rust re-applies the save when the name targets the active profile —
      // reached via edit AND via "Add profile" reusing that name — so run the
      // same reachability probe and session warning the dropdown switch does.
      final affectsActive = entry.name == state.active;
      if (affectsActive) {
        if (!await _testProfileServers(entry)) {
          return;
        }
        if (await _hasActiveSessions() &&
            !await _confirmEndSessionsAndSwitch()) {
          return;
        }
      }
      final oldApiServer = affectsActive ? await bind.mainGetApiServer() : '';
      final result = await runServerProfileCommand(
          {'op': 'upsert', 'profile': entry.toJson()});
      if (!result.ok) {
        setState(() => msg = _commandErrorMessage(
            result, 'Invalid server configuration'));
        return;
      }
      state = result;
      loaded = true;
      setState(() => editing = false);
      if (affectsActive) {
        await _logoutIfApiServerChanged(oldApiServer);
        unawaited(UserModel.updateOtherModels());
      }
    }

    Future<void> deleteProfile(String name) async {
      // Deleting the active profile falls back to the built-in defaults, which
      // ends sessions; confirm first and let the old-API logout run afterwards.
      final isActive = name == state.active;
      if (isActive &&
          await _hasActiveSessions() &&
          !await _confirmEndSessionsAndSwitch()) {
        return;
      }
      final oldApiServer = isActive ? await bind.mainGetApiServer() : '';
      final result =
          await runServerProfileCommand({'op': 'delete', 'name': name});
      if (!result.ok) {
        showToast(
            _commandErrorMessage(result, 'Could not update server profiles'));
        return;
      }
      state = result;
      loaded = true;
      setState(() {});
      if (isActive) {
        await _logoutIfApiServerChanged(oldApiServer);
        unawaited(UserModel.updateOtherModels());
      }
    }

    Widget formField(String label, TextEditingController controller,
        {String? Function(String?)? validator,
        bool autofocus = false,
        bool enabled = true}) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(
          children: [
            SizedBox(
              width: 120,
              child: Text(label),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: TextFormField(
                controller: controller,
                autofocus: autofocus,
                enabled: enabled,
                autovalidateMode: AutovalidateMode.onUserInteraction,
                validator: validator,
                decoration: const InputDecoration(
                    isDense: true, contentPadding: EdgeInsets.symmetric(horizontal: 8, vertical: 12)),
              ).workaroundFreezeLinuxMint(),
            ),
          ],
        ),
      );
    }

    Widget buildForm() {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // The name keys the profile (and the active marker), so editing an
          // existing profile changes its servers, not its name.
          formField(
            translate('Profile name'),
            nameCtrl,
            autofocus: true,
            enabled: !editingExisting,
            validator: (v) => (v == null || v.trim().isEmpty)
                ? translate('Invalid server configuration')
                : null,
          ),
          formField(
            translate('ID Server'),
            idCtrl,
            validator: (v) => (v == null || v.trim().isEmpty)
                ? translate('Invalid server configuration')
                : null,
          ),
          formField(translate('Relay Server'), relayCtrl),
          formField(translate('API Server'), apiCtrl, validator: (v) {
            if (v != null && v.isNotEmpty) {
              if (!(v.startsWith('http://') || v.startsWith('https://'))) {
                return translate('invalid_http');
              }
            }
            return null;
          }),
          formField('Key', keyCtrl),
          if (msg.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(msg, style: const TextStyle(color: Colors.red)),
            ),
        ],
      );
    }

    Widget buildList() {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (!loaded)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 12),
              child: LinearProgressIndicator(),
            ),
          for (final profile in state.profiles)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Row(
                children: [
                  SizedBox(
                    width: 24,
                    child: state.active == profile.name
                        ? Tooltip(
                            message: translate('Active profile'),
                            child: const Icon(Icons.check, size: 18),
                          )
                        : null,
                  ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(profile.name,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontWeight: FontWeight.bold)),
                        Text(profile.host,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: 12)),
                      ],
                    ),
                  ),
                  IconButton(
                    icon: const Icon(Icons.edit_outlined, size: 18),
                    tooltip: translate('Edit profile'),
                    onPressed: () => openForm(profile: profile),
                  ),
                  IconButton(
                    icon: const Icon(Icons.delete_outline, size: 18),
                    tooltip: translate('Delete profile'),
                    onPressed: () => deleteProfile(profile.name),
                  ),
                ],
              ),
            ),
          if (loaded && state.profiles.isEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Text(translate('Default server (built-in)')),
            ),
        ],
      );
    }

    return CustomAlertDialog(
      title: Text(translate('Manage server profiles…')),
      content: ConstrainedBox(
        constraints: const BoxConstraints(minWidth: 500, minHeight: 120),
        child: Form(
          key: formKey,
          child: editing
              ? buildForm()
              : ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 400),
                  child: SingleChildScrollView(child: buildList()),
                ),
        ),
      ),
      actions: [
        if (!editing)
          dialogButton('Cancel', onPressed: close, isOutline: true)
        else
          dialogButton('Cancel',
              onPressed: () => setState(() {
                    editing = false;
                    msg = '';
                  }),
              isOutline: true),
        if (!editing)
          dialogButton('Add profile', onPressed: () => openForm())
        else
          dialogButton('OK', onPressed: saveProfile),
      ],
      onCancel: close,
    );
  });
}

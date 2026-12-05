import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../src/rust/api/vault_surface.dart' as vault;
import '../state/app_state.dart';

/// Dev-credential prefill (`--dart-define=B2_KEY_ID=... B2_APP_KEY=...`).
/// The user opts into persistence via the "save for next launch" switch;
/// unsaved connections stay loose (memory only, no auto-resume).
const _envKeyId = String.fromEnvironment('B2_KEY_ID');
const _envAppKey = String.fromEnvironment('B2_APP_KEY');

/// Connect card + live profile. Slice-1: authorize; slice-3: opt-in vault
/// persistence with loud degraded banners (D4).
class ConnectionPage extends StatefulWidget {
  const ConnectionPage({super.key});

  @override
  State<ConnectionPage> createState() => _ConnectionPageState();
}

class _ConnectionPageState extends State<ConnectionPage> {
  late final keyId = TextEditingController(
    text: _envKeyId.isEmpty ? '' : _envKeyId,
  );
  late final appKey = TextEditingController(
    text: _envAppKey.isEmpty ? '' : _envAppKey,
  );
  final connectionName = TextEditingController();
  final fallbackPassphrase = TextEditingController();
  bool showKey = false;
  bool saveConnection = false;

  @override
  void dispose() {
    keyId.dispose();
    appKey.dispose();
    connectionName.dispose();
    fallbackPassphrase.dispose();
    super.dispose();
  }

  void _connect(BuildContext context) {
    final state = AppStateScope.of(context, listen: false);
    final status = state.vaultStatus;
    // The fallback vault only exists when the OS keyring is unavailable;
    // its passphrase matters exactly then (D4 degraded path).
    final passphrase =
        (status?.passphraseRequired ?? false) &&
            fallbackPassphrase.text.trim().isNotEmpty
        ? fallbackPassphrase.text.trim()
        : null;
    final name = saveConnection && connectionName.text.trim().isNotEmpty
        ? connectionName.text.trim()
        : null;
    state.connect(
      keyId.text.trim(),
      appKey.text.trim(),
      save: saveConnection,
      connectionName: name,
      fallbackPassphrase: passphrase,
    );
  }

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    final profile = state.profile;
    final status = state.vaultStatus;
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 640),
        child: ListView(
          padding: const EdgeInsets.all(24),
          shrinkWrap: true,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    'Connect to Backblaze B2',
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                ),
                if (_envKeyId.isNotEmpty)
                  const Chip(
                    label: Text('dev prefill'),
                    visualDensity: VisualDensity.compact,
                  ),
              ],
            ),
            const SizedBox(height: 8),
            const Text(
              'Dev mode: values are prefilled from --dart-define when present. '
              'Connections are memory-only unless you tick "save for next launch".',
            ),
            if (status?.degraded != null) ...[
              const SizedBox(height: 16),
              _NoticeCard(
                text: status!.degraded!,
                error: true,
                icon: Icons.warning_amber_outlined,
              ),
            ],
            if (state.vaultBanner != null) ...[
              const SizedBox(height: 16),
              _NoticeCard(
                text: state.vaultBanner!,
                icon: Icons.bookmark_added_outlined,
              ),
            ],
            const SizedBox(height: 16),
            TextField(
              controller: keyId,
              decoration: const InputDecoration(
                border: OutlineInputBorder(),
                labelText: 'Key ID',
                prefixIcon: Icon(Icons.person_outline),
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: appKey,
              obscureText: !showKey,
              autofillHints: const [AutofillHints.password],
              inputFormatters: [
                FilteringTextInputFormatter.singleLineFormatter,
              ],
              decoration: InputDecoration(
                border: const OutlineInputBorder(),
                labelText: 'Application key',
                prefixIcon: const Icon(Icons.key_outlined),
                suffixIcon: IconButton(
                  icon: Icon(
                    showKey
                        ? Icons.visibility_off_outlined
                        : Icons.visibility_outlined,
                  ),
                  onPressed: () => setState(() => showKey = !showKey),
                ),
              ),
            ),
            const SizedBox(height: 12),
            SwitchListTile(
              value: saveConnection,
              onChanged: (value) => setState(() => saveConnection = value),
              title: const Text('Save for next launch'),
              subtitle: Text(
                (status?.passphraseRequired ?? false)
                    ? 'Encrypts to a local file guarded by the fallback passphrase below.'
                    : 'Stores the app key in the OS keyring — next launch connects silently.',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            if (saveConnection) ...[
              const SizedBox(height: 4),
              TextField(
                controller: connectionName,
                decoration: InputDecoration(
                  border: const OutlineInputBorder(),
                  labelText: 'Connection name',
                  hintText: keyId.text.isEmpty
                      ? 'e.g. Main account'
                      : keyId.text,
                  prefixIcon: const Icon(Icons.label_outline),
                ),
              ),
            ],
            if (status?.passphraseRequired ?? false) ...[
              const SizedBox(height: 8),
              TextField(
                controller: fallbackPassphrase,
                obscureText: true,
                inputFormatters: [
                  FilteringTextInputFormatter.singleLineFormatter,
                ],
                decoration: const InputDecoration(
                  border: OutlineInputBorder(),
                  labelText: 'Fallback vault passphrase',
                  helperText:
                      'Only used when no OS keyring is available. '
                      'Losing it means re-entering keys.',
                  prefixIcon: Icon(Icons.enhanced_encryption_outlined),
                ),
              ),
            ],
            const SizedBox(height: 16),
            Row(
              children: [
                FilledButton.icon(
                  icon: state.connecting
                      ? const SizedBox(
                          width: 16,
                          height: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.link),
                  label: Text(state.isConnected ? 'Reconnect' : 'Connect'),
                  onPressed: state.connecting ? null : () => _connect(context),
                ),
                const SizedBox(width: 12),
                if (state.isConnected)
                  OutlinedButton.icon(
                    icon: const Icon(Icons.link_off),
                    label: const Text('Disconnect'),
                    onPressed: state.connecting
                        ? null
                        : () => state.disconnect(),
                  ),
              ],
            ),
            if (state.connectionError != null) ...[
              const SizedBox(height: 16),
              _ErrorCard(text: state.connectionError!),
            ],
            if (state.vaultError != null) ...[
              const SizedBox(height: 12),
              _ErrorCard(text: state.vaultError!),
            ],
            if (profile != null) ...[
              const SizedBox(height: 24),
              Text(
                'Connected account',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: 6,
                    children: [
                      Text('account: ${profile.accountId}'),
                      Text('api: ${profile.apiUrl}'),
                      Text('download: ${profile.downloadUrl}'),
                      Text('s3: ${profile.s3ApiUrl}'),
                      const SizedBox(height: 4),
                      Wrap(
                        spacing: 6,
                        runSpacing: 4,
                        children: profile.allowedCapabilities
                            .map(
                              (c) => Chip(
                                label: Text(c),
                                visualDensity: VisualDensity.compact,
                              ),
                            )
                            .toList(),
                      ),
                    ],
                  ),
                ),
              ),
            ],
            if (state.savedConnections.isNotEmpty) ...[
              const SizedBox(height: 24),
              Text(
                'Your connections',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              for (final saved in state.savedConnections)
                Card(
                  child: ListTile(
                    leading: const Icon(Icons.vpn_key_outlined),
                    title: Text(
                      state.liveConnectionId == saved.connectionId
                          ? '${saved.displayName} (in use here)'
                          : saved.displayName,
                    ),
                    subtitle: Text(
                      _rowSubtitle(state, saved),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                    trailing: PopupMenuButton<String>(
                      tooltip: 'Connection actions',
                      onSelected: (verb) => _onRowVerb(context, verb, saved),
                      itemBuilder: (context) => [
                        PopupMenuItem(
                          value: 'use',
                          enabled:
                              state.liveConnectionId != saved.connectionId &&
                              !state.vaultBusy &&
                              !state.connecting,
                          child: const Text('Use here'),
                        ),
                        PopupMenuItem(
                          value: 'recheck',
                          enabled: !state.vaultBusy && !state.connecting,
                          child: const Text('Re-check key'),
                        ),
                        PopupMenuItem(
                          value: 'forget',
                          enabled: !state.vaultBusy && !state.connecting,
                          child: const Text('Forget…'),
                        ),
                      ],
                    ),
                  ),
                ),
              const SizedBox(height: 8),
              Text(
                'When exactly one connection is saved, this app quietly reconnects it at launch.',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ],
        ),
      ),
    );
  }

  String _rowSubtitle(AppState state, vault.SavedConnectionDto saved) {
    final bits = [
      saved.keyId,
      if (saved.bucketName.isNotEmpty) 'bound to ${saved.bucketName}',
      if (saved.lastAuthorized.isNotEmpty) 'last used ${saved.lastAuthorized}',
      if (state.liveConnectionId == saved.connectionId) 'in use now',
    ];
    return bits.join(' · ');
  }

  /// Row-menu verbs (locked word-for-word at design approval). "Use
  /// here" = this saved connection becomes the live one; "Re-check key"
  /// revalidates without switching; "Forget…" opens the two-step confirm.
  void _onRowVerb(
    BuildContext context,
    String verb,
    vault.SavedConnectionDto saved,
  ) {
    final state = AppStateScope.of(context, listen: false);
    switch (verb) {
      case 'use':
        unawaited(
          state.restoreSaved(
            saved.connectionId,
            notice: 'Connected "${saved.displayName}" here.',
          ),
        );
      case 'recheck':
        unawaited(state.recheckSaved(saved.connectionId));
      case 'forget':
        unawaited(_confirmForgetFlow(context, state, saved));
    }
  }

  /// The S3 two-step forget (locked law). Step 1 = are-you-sure, naming
  /// what's irreversible + the T011 resume line. Step 2 = the typed
  /// confirmation word — the bound bucket's name when there is one, the
  /// connection's name otherwise. Only then the hard forget through the
  /// single bridge op.
  Future<void> _confirmForgetFlow(
    BuildContext context,
    AppState state,
    vault.SavedConnectionDto saved,
  ) async {
    final boundToBucket = saved.bucketName.isNotEmpty;
    final confirmWord = boundToBucket ? saved.bucketName : saved.displayName;
    final stepOne = await showDialog<bool>(
      context: context,
      builder: (_) => _ForgetStep1Dialog(name: saved.displayName),
    );
    if (stepOne != true || !context.mounted) return;
    final stepTwo = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (_) => _ForgetStep2Dialog(
        name: saved.displayName,
        requiredWord: confirmWord,
        wordKind: boundToBucket ? 'the bucket name' : "the connection's name",
      ),
    );
    if (stepTwo != true) return;
    await state.forgetSaved(saved.connectionId);
  }
}

class _NoticeCard extends StatelessWidget {
  const _NoticeCard({
    required this.text,
    required this.icon,
    this.error = false,
  });
  final String text;
  final IconData icon;
  final bool error;

  @override
  Widget build(BuildContext context) {
    final colors = error
        ? Theme.of(context).colorScheme.errorContainer
        : Theme.of(context).colorScheme.secondaryContainer;
    return Card(
      color: colors,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Row(
          children: [
            Icon(icon, color: Theme.of(context).colorScheme.onErrorContainer),
            const SizedBox(width: 8),
            Expanded(
              child: Text(text, style: Theme.of(context).textTheme.bodyMedium),
            ),
          ],
        ),
      ),
    );
  }
}

class _ErrorCard extends StatelessWidget {
  const _ErrorCard({required this.text});
  final String text;

  @override
  Widget build(BuildContext context) {
    return _NoticeCard(text: text, error: true, icon: Icons.error_outline);
  }
}

/// S3 step 1 — are you sure: names what's irreversible (device-local by
/// law: Backblaze keeps the key) + the T011 resume line in plain words.
class _ForgetStep1Dialog extends StatelessWidget {
  const _ForgetStep1Dialog({required this.name});
  final String name;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text('Forget "$name"?'),
      content: const Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 8,
        children: [
          Text('This deletes, from this device only:'),
          Text('• the key in this device\'s secure storage'),
          Text('• the saved connection profile'),
          SizedBox(height: 4),
          Text(
            'Unfinished transfers for this bucket stay on disk and will pick '
            'back up if you connect the same bucket again — remove them in '
            'Transfers first if that\'s not what you want.',
          ),
          SizedBox(height: 4),
          Text('Backblaze keeps the key — only this device forgets it.'),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, true),
          child: const Text('Continue'),
        ),
      ],
    );
  }
}

/// S3 step 2 — the typed confirmation word. The button stays disabled
/// until the typed text matches exactly (locked law); only then does the
/// hard forget fire through the single rust op.
class _ForgetStep2Dialog extends StatefulWidget {
  const _ForgetStep2Dialog({
    required this.name,
    required this.requiredWord,
    required this.wordKind,
  });

  final String name;
  final String requiredWord;
  final String wordKind;

  @override
  State<_ForgetStep2Dialog> createState() => _ForgetStep2DialogState();
}

class _ForgetStep2DialogState extends State<_ForgetStep2Dialog> {
  final _typed = TextEditingController();

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final matches = _typed.text == widget.requiredWord;
    return AlertDialog(
      title: Text('Forget "${widget.name}"'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 8,
        children: [
          Text(
            'This cannot be undone. Type ${widget.wordKind} '
            '"${widget.requiredWord}" to confirm.',
          ),
          const Text('Backblaze keeps the key — only this device forgets it.'),
          TextField(
            controller: _typed,
            autofocus: true,
            onChanged: (_) => setState(() {}),
            decoration: const InputDecoration(border: OutlineInputBorder()),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          style: FilledButton.styleFrom(
            backgroundColor: Theme.of(context).colorScheme.error,
            foregroundColor: Theme.of(context).colorScheme.onError,
          ),
          onPressed: matches ? () => Navigator.pop(context, true) : null,
          child: const Text('Forget'),
        ),
      ],
    );
  }
}

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../state/app_state.dart';


/// Dev-credential prefill (`--dart-define=B2_KEY_ID=... B2_APP_KEY=...`).
/// The T009 vault replaces this handoff — nothing here persists.
const _envKeyId = String.fromEnvironment('B2_KEY_ID');
const _envAppKey = String.fromEnvironment('B2_APP_KEY');

/// Connect card + live profile. Slice-1: authorize is the whole contract.
class ConnectionPage extends StatefulWidget {
  const ConnectionPage({super.key});

  @override
  State<ConnectionPage> createState() => _ConnectionPageState();
}

class _ConnectionPageState extends State<ConnectionPage> {
  late final keyId = TextEditingController(text: _envKeyId.isEmpty ? '' : _envKeyId);
  late final appKey = TextEditingController(text: _envAppKey.isEmpty ? '' : _envAppKey);
  bool showKey = false;

  @override
  void dispose() {
    keyId.dispose();
    appKey.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    final profile = state.profile;
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 640),
        child: ListView(
          padding: const EdgeInsets.all(24),
          shrinkWrap: true,
          children: [
            Text('Connect to Backblaze B2', style: Theme.of(context).textTheme.titleLarge),
            const SizedBox(height: 8),
            const Text(
              'Dev mode: values are prefilled from --dart-define when present. '
              'They stay in memory for this app session only (vault lands in T009).',
            ),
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
              inputFormatters: [FilteringTextInputFormatter.singleLineFormatter],
              decoration: InputDecoration(
                border: const OutlineInputBorder(),
                labelText: 'Application key',
                prefixIcon: const Icon(Icons.key_outlined),
                suffixIcon: IconButton(
                  icon: Icon(showKey ? Icons.visibility_off_outlined : Icons.visibility_outlined),
                  onPressed: () => setState(() => showKey = !showKey),
                ),
              ),
            ),
            const SizedBox(height: 16),
            Row(
              children: [
                FilledButton.icon(
                  icon: state.connecting
                      ? const SizedBox(
                          width: 16, height: 16,
                          child: CircularProgressIndicator(strokeWidth: 2))
                      : const Icon(Icons.link),
                  label: Text(state.isConnected ? 'Reconnect' : 'Connect'),
                  onPressed: state.connecting ? null : () => state.connect(keyId.text.trim(), appKey.text.trim()),
                ),
                const SizedBox(width: 12),
                if (state.isConnected)
                  OutlinedButton.icon(
                    icon: const Icon(Icons.link_off),
                    label: const Text('Disconnect'),
                    onPressed: state.connecting ? null : () => state.disconnect(),
                  ),
              ],
            ),
            if (state.connectionError != null) ...[
              const SizedBox(height: 16),
              _ErrorCard(text: state.connectionError!),
            ],
            if (profile != null) ...[
              const SizedBox(height: 24),
              Text('Connected account', style: Theme.of(context).textTheme.titleMedium),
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
                        spacing: 6, runSpacing: 4,
                        children: profile.allowedCapabilities
                            .map((c) => Chip(label: Text(c), visualDensity: VisualDensity.compact))
                            .toList(),
                      ),
                    ],
                  ),
                ),
              ),
            ],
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
    return Card(
      color: Theme.of(context).colorScheme.errorContainer,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Row(
          children: [
            Icon(Icons.error_outline, color: Theme.of(context).colorScheme.onErrorContainer),
            const SizedBox(width: 8),
            Expanded(child: Text(text, style: Theme.of(context).textTheme.bodyMedium)),
          ],
        ),
      ),
    );
  }
}

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../src/rust/api/app_surface.dart';
import '../src/rust/api/config_surface.dart' as config;
import '../src/rust/api/vault_surface.dart' as vault;
import '../state/app_state.dart';
import '../util/format.dart';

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

  /// Defensive one-shot bucket refresh for the recycle card — buckets
  /// normally load in the connect/restore paths; boot-glitch safety only.
  bool _bucketsTried = false;

  /// S2 edit mode: the connection id being edited (null = add mode). The
  /// key id is the row's identity (locked); the friendly name is shown
  /// locked; a typed app key re-validates + re-stashes, an empty one just
  /// re-checks the stored key.
  String? _editingConnectionId;

  @override
  void dispose() {
    keyId.dispose();
    appKey.dispose();
    connectionName.dispose();
    fallbackPassphrase.dispose();
    super.dispose();
  }

  /// S2 add mode: fresh authorize round-trip → optional persist.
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

  /// S2 edit mode: re-validate the edited row (typed key → authorize +
  /// re-stash; empty key → stored-key re-check), then leave edit mode.
  void _revalidate(BuildContext context) {
    final state = AppStateScope.of(context, listen: false);
    final row = _editingRow(state);
    if (row == null) return;
    final status = state.vaultStatus;
    final passphrase =
        (status?.passphraseRequired ?? false) &&
            fallbackPassphrase.text.trim().isNotEmpty
        ? fallbackPassphrase.text.trim()
        : null;
    unawaited(
      state
          .revalidateSaved(
            row,
            appKey: appKey.text.trim(),
            fallbackPassphrase: passphrase,
          )
          .then((ok) {
            if (ok && mounted) _exitEdit(keepDevPrefill: true);
          }),
    );
  }

  vault.SavedConnectionDto? _editingRow(AppState state) {
    final id = _editingConnectionId;
    if (id == null) return null;
    for (final saved in state.savedConnections) {
      if (saved.connectionId == id) return saved;
    }
    return null;
  }

  void _enterEdit(vault.SavedConnectionDto saved) {
    setState(() {
      _editingConnectionId = saved.connectionId;
      keyId.text = saved.keyId; // locked identity, shown read-only
      connectionName.text = saved.displayName; // locked name
      appKey.clear();
    });
  }

  void _exitEdit({required bool keepDevPrefill}) {
    setState(() {
      _editingConnectionId = null;
      keyId.text = keepDevPrefill ? _envKeyId : '';
      appKey.clear();
      connectionName.clear();
    });
  }

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    final profile = state.profile;
    final status = state.vaultStatus;
    // T028 s4: the recycle card needs the bucket list; one defensive
    // refresh when a live connection exists but no walk has landed yet.
    if (!_bucketsTried && profile != null && state.buckets.isEmpty) {
      _bucketsTried = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        AppStateScope.of(context, listen: false).refreshBuckets();
      });
    }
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
                    _editingConnectionId == null
                        ? 'Connect to Backblaze B2'
                        : 'Edit connection',
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                ),
                if (_envKeyId.isNotEmpty && _editingConnectionId == null)
                  const Chip(
                    label: Text('dev prefill'),
                    visualDensity: VisualDensity.compact,
                  ),
              ],
            ),
            const SizedBox(height: 8),
            if (_editingConnectionId == null)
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
              enabled: _editingConnectionId == null, // locked identity
              decoration: const InputDecoration(
                border: OutlineInputBorder(),
                labelText: 'Account key ID',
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
            if (_editingConnectionId != null)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Text(
                  'Leave the key empty to re-check the stored key; type it to '
                  're-check and save a replacement.',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            if (_editingConnectionId == null) ...[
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
            ] else ...[
              const SizedBox(height: 12),
              TextField(
                controller: connectionName,
                enabled: false, // edit law: friendly name locked
                decoration: const InputDecoration(
                  border: OutlineInputBorder(),
                  labelText: 'Connection name',
                  prefixIcon: Icon(Icons.lock_outline),
                ),
              ),
            ],
            if (status?.passphraseRequired ?? false) ...[
              const SizedBox(height: 8),
              Theme(
                data: Theme.of(
                  context,
                ).copyWith(dividerColor: Colors.transparent),
                child: ExpansionTile(
                  title: const Text('Advanced'),
                  controlAffinity: ListTileControlAffinity.leading,
                  childrenPadding: const EdgeInsets.symmetric(horizontal: 8),
                  children: [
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
                ),
              ),
            ],
            const SizedBox(height: 16),
            Row(
              children: [
                if (_editingConnectionId != null) ...[
                  FilledButton.icon(
                    icon: state.vaultBusy
                        ? const SizedBox(
                            width: 16,
                            height: 16,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.key_outlined),
                    label: const Text('Re-check key'),
                    onPressed: state.vaultBusy
                        ? null
                        : () => _revalidate(context),
                  ),
                  const SizedBox(width: 12),
                  OutlinedButton(
                    onPressed: state.vaultBusy
                        ? null
                        : () => _exitEdit(keepDevPrefill: true),
                    child: const Text('Cancel'),
                  ),
                ] else ...[
                  FilledButton.icon(
                    icon: state.connecting
                        ? const SizedBox(
                            width: 16,
                            height: 16,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.link),
                    label: Text(state.isConnected ? 'Reconnect' : 'Connect'),
                    onPressed: state.connecting
                        ? null
                        : () => _connect(context),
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
              ],
            ),
            if (state.connectionError != null) ...[
              const SizedBox(height: 16),
              if (state.authRejected)
                _RejectedKeyCard(detail: state.connectionError!)
              else
                _ErrorCard(text: state.connectionError!),
            ],
            if (state.vaultError != null) ...[
              const SizedBox(height: 12),
              if (state.authRejected)
                _RejectedKeyCard(detail: state.vaultError!)
              else
                _ErrorCard(text: state.vaultError!),
            ],
            if (profile != null) ...[
              const SizedBox(height: 24),
              Text(
                'Recycle bin',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              // T028 slice 4 — bucket settings bind on a connection basis
              // (user law 2026-12-08). Per-bucket recycle toggle: ON = the
              // trash-prefix lifecycle rule (park copies, purge ≈ 8 days
              // server-side); OFF = deletes remove permanently. Observed
              // truth always (list refresh after every flip), and without
              // writeBuckets the toggle disables loud — the read-only
              // fallback names the web console, never silently pretends.
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: 4,
                    children: [
                      Text(
                        state.buckets.isEmpty
                            ? 'The bucket list has not loaded yet.'
                            : 'Deletes move to trash: a full copy parks in "trash/" and '
                                  'B2 purges it server-side ~8 days later.',
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                      if (state.recycleError != null)
                        Text(
                          state.recycleError!,
                          style: Theme.of(context).textTheme.bodySmall
                              ?.copyWith(
                                color: Theme.of(context).colorScheme.error,
                              ),
                        ),
                      for (final bucket in state.buckets)
                        // ignore: avoid_redundant_argument_values
                        SwitchListTile(
                          contentPadding: EdgeInsets.zero,
                          value: bucket.recycleDays != null,
                          onChanged:
                              state.recycleBusy || !bucket.canWriteBuckets
                              ? null
                              : (on) => state.setRecycle(
                                  bucketId: bucket.bucketId,
                                  enabled: on,
                                ),
                          title: Text(bucket.bucketName),
                          subtitle: Text(
                            _recycleRowSubtitle(state, bucket),
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 24),
              // T029 slice 1 — the gate setting (global, per user law: bucket
              // settings bind per-connection; app settings live here too).
              Text('Downloads', style: Theme.of(context).textTheme.titleMedium),
              const SizedBox(height: 8),
              _DownloadGateCard(state: state),
              _UsageSection(state: state),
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
                      Text(_worksWith(state, profile)),
                      const Text('What it can do here:'),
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
                      Text(
                        'These words come from Backblaze — they describe '
                        'what this key is allowed to do.',
                        style: Theme.of(context).textTheme.bodySmall,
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
                    onTap: state.vaultBusy || state.connecting
                        ? null
                        : () => _enterEdit(saved),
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

  /// T028 s4 — the recycle row's honest per-state sentence.
  String _recycleRowSubtitle(AppState state, BucketDto bucket) {
    if (!bucket.canWriteBuckets) {
      return 'managed in the web console — this key can read the rule '
          'but not change it';
    }
    return bucket.recycleDays != null
        ? 'ON — trash copies park, then purge ≈ ${bucket.recycleDays} '
              'days after hiding (server-side)'
        : 'OFF — deletes remove permanently, no trash copy';
  }

  /// The S2 "This key works with" line. Scope lives on the profile
  /// (`allowed.buckets` ids + the documented single-bucket fields); names
  /// resolve against the fetched bucket list — a restricted key only ever
  /// sees its own bucket there. Raw ids stay visible when the key grants a
  /// bucket the listing does not show (deleted or renamend).
  String _worksWith(AppState state, ConnectionProfileDto profile) {
    if (profile.allowedBucketName != null) {
      return 'This key works with: ${profile.allowedBucketName}';
    }
    final ids = [
      ...profile.allowedBucketIds,
      if (profile.allowedBucketId != null) profile.allowedBucketId!,
    ];
    final names = ids
        .map((id) {
          for (final bucket in state.buckets) {
            if (bucket.bucketId == id) return bucket.bucketName;
          }
          return id; // not in the listing — the raw id is the honest fallback
        })
        .toSet()
        .toList();
    if (names.isEmpty) {
      return 'This key works with: every bucket on this Backblaze account';
    }
    if (names.length == 1) return 'This key works with: ${names.single}';
    return 'This key works with: ${names.join(', ')}';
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

/// T030 s1 — app-counted wire usage. The ledger only knows what THIS app
/// sent (Backblaze offers apps no usage/caps API — that sentence lives right
/// in the card); the newest day leads the list, absent days stay absent.
/// Loads like the gate card: first build, once (completed transfers refresh
/// it from the event hook in AppState). Only exists inside the connected
/// block, so an offline shell never touches the db bridge.
class _UsageSection extends StatefulWidget {
  const _UsageSection({required this.state});
  final AppState state;

  @override
  State<_UsageSection> createState() => _UsageSectionState();
}

class _UsageSectionState extends State<_UsageSection> {
  final _gbField = TextEditingController();
  bool _saving = false;
  bool _prefilled = false;

  @override
  void initState() {
    super.initState();
    if (!widget.state.usageLoaded && !widget.state.usageLoading) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) widget.state.refreshUsage();
      });
    }
    // The cap rides the same gate-card law: one read on first build; writes
    // re-read through [AppState.setDailyCap].
    if (!widget.state.capLoaded && !widget.state.capLoading) {
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        await widget.state.loadDailyCap();
        if (mounted) _syncGbField();
      });
    }
  }

  @override
  void dispose() {
    _gbField.dispose();
    super.dispose();
  }

  /// Prefill the GB field from the read-back cap exactly once.
  void _syncGbField() {
    if (_prefilled) return;
    final cap = widget.state.dailyDownloadCapBytes;
    setState(() {
      _gbField.text = cap == null
          ? ''
          : (cap ~/ BigInt.from(1000000000)).toString();
      _prefilled = true;
    });
  }

  @override
  Widget build(BuildContext context) {
    final days = widget.state.usageLedger;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SizedBox(height: 24),
        Text(
          'Wire usage (this app)',
          style: Theme.of(context).textTheme.titleMedium,
        ),
        const SizedBox(height: 8),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (days.isEmpty) const Text('No wire traffic recorded yet.'),
                for (final d in days)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 2),
                    child: Text(
                      '${_dayLabel(d)}: ↑ ${d.uploadBytes.prettyBytes()}'
                      '  ↓ ${d.downloadBytes.prettyBytes()}'
                      '${d.copyBytes > BigInt.zero ? '  (+${d.copyBytes.prettyBytes()} server-side)' : ''}'
                      '${d.deletedObjects > BigInt.zero ? ', ${d.deletedObjects} deleted for good' : ''}',
                    ),
                  ),
                const SizedBox(height: 6),
                Text(
                  "Counts what this app sends per day. Backblaze shows the account's "
                  "true usage in your web console — apps can't read that.",
                  style: Theme.of(context).textTheme.bodySmall,
                ),
                const SizedBox(height: 10),
                _buildCapBlock(context, days),
              ],
            ),
          ),
        ),
      ],
    );
  }

  /// T030 s2 — the declared daily download cap, percent guardrails
  /// (warn ≥80%, loud ≥95%) and the cap-hit state. Guardrail sentences
  /// carry the words — color alone must never be the message. GB means the
  /// console's units (10⁹ bytes); the cap editor deals in whole GB.
  Widget _buildCapBlock(BuildContext context, List<UsageDayDto> days) {
    final state = widget.state;
    final theme = Theme.of(context);
    final today = utcDayStamp(DateTime.now());
    final cap = state.dailyDownloadCapBytes;

    final Widget reader;
    if (!state.capLoaded) {
      reader = Text('Reading your declared cap…', style: theme.textTheme.bodySmall);
    } else if (cap == null) {
      reader = Text(
        "Declare your daily download cap (whole GB — from the Backblaze web "
        "console's Caps & Alerts page) to see how close to the wall we are.",
        style: theme.textTheme.bodySmall,
      );
    } else {
      final gb = cap ~/ BigInt.from(1000000000);
      final todayBytes = days
          .where((d) => d.day == today)
          .fold(BigInt.zero, (sum, d) => sum + d.downloadBytes);
      final percent =
          cap > BigInt.zero ? (todayBytes * BigInt.from(100)) ~/ cap : BigInt.zero;
      final loud = percent >= BigInt.from(95);
      final warn = !loud && percent >= BigInt.from(80);
      final hitToday = state.capHitDay == today;
      reader = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '$percent% of your $gb GB daily download cap',
            style: loud
                ? theme.textTheme.bodyLarge?.copyWith(color: theme.colorScheme.error)
                : warn
                    ? theme.textTheme.bodyLarge?.copyWith(
                        color: Colors.orange.shade800)
                    : null,
          ),
          if (loud)
            Text(
              'Cap nearly gone — hold off big downloads until the reset.',
              style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.error),
            ),
          if (warn)
            const Text('Over 80% of the cap — the wall is getting close.'),
          if (hitToday)
            Text(
              'Daily download cap hit today — downloads and server-side copies wait '
              "for Backblaze's reset (usually by midnight UTC). Nothing is lost.",
              style: theme.textTheme.bodyMedium?.copyWith(color: theme.colorScheme.error),
            ),
        ],
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 6,
      children: [
        reader,
        if (state.capError != null)
          Text(
            state.capError!,
            style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.error),
          ),
        Row(
          children: [
            SizedBox(
              width: 140,
              child: TextField(
                controller: _gbField,
                keyboardType: TextInputType.number,
                inputFormatters: [FilteringTextInputFormatter.allow(RegExp(r'[0-9]'))],
                decoration: const InputDecoration(
                  isDense: true,
                  border: OutlineInputBorder(),
                  labelText: 'Daily cap (GB)',
                ),
              ),
            ),
            const SizedBox(width: 8),
            FilledButton.tonal(
              onPressed: _saving ? null : () => _saveGb(),
              child: const Text('Save cap'),
            ),
            if (widget.state.dailyDownloadCapBytes != null) ...[
              const SizedBox(width: 8),
              TextButton(
                onPressed: _saving ? null : () => _clearCap(),
                child: const Text('Clear'),
              ),
            ],
          ],
        ),
      ],
    );
  }

  /// Parse the typed GB (console units) to bytes and persist. Junk gives a
  /// loud inline sentence, never a silent no-op.
  Future<void> _saveGb() async {
    final gb = int.tryParse(_gbField.text.trim());
    if (gb == null) {
      setState(() => widget.state.capError = 'Whole GB please — a number like 250.');
      return;
    }
    setState(() => _saving = true);
    await widget.state.setDailyCap(BigInt.from(gb) * BigInt.from(1000000000));
    if (mounted) setState(() => _saving = false);
  }

  Future<void> _clearCap() async {
    setState(() => _saving = true);
    await widget.state.setDailyCap(null);
    if (mounted) {
      setState(() {
        _saving = false;
        _prefilled = false;
        _gbField.text = '';
      });
    }
  }

  /// The ledger's newest day gets "Today" when it is today (UTC, matching
  /// the db's day keys); older days render as their YYYY-MM-DD string.
  String _dayLabel(UsageDayDto d) {
    return d.day == utcDayStamp(DateTime.now()) ? 'Today' : d.day;
  }
}

/// T029 slice 1 — the download collision gate (Ask / Skip-identical /
/// Save-as-new), global default with an honest sentence per mode. The
/// per-download override (slice 2) defaults to this; the dialog work is
/// later slices. Reads are db-backed observed truth (loadDownloadCollision
/// on first build + after every write).
class _DownloadGateCard extends StatefulWidget {
  const _DownloadGateCard({required this.state});
  final AppState state;

  @override
  State<_DownloadGateCard> createState() => _DownloadGateCardState();
}

class _DownloadGateCardState extends State<_DownloadGateCard> {
  bool _loaded = false;

  @override
  void initState() {
    super.initState();
    // Read the persisted mode once the card first shows; retries stay
    // user-driven (the Refresh button re-reads).
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      await widget.state.loadDownloadCollision();
      if (mounted) setState(() => _loaded = true);
    });
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    final theme = Theme.of(context);
    final mode = state.downloadCollision;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 6,
          children: [
            Text(
              'When a file with the same name already exists where you\'re '
              'downloading:',
              style: theme.textTheme.bodySmall,
            ),
            SegmentedButton<config.DownloadCollisionDto>(
              segments: const [
                ButtonSegment(
                  value: config.DownloadCollisionDto.ask,
                  label: Text('Ask'),
                ),
                ButtonSegment(
                  value: config.DownloadCollisionDto.skipIdentical,
                  label: Text('Skip identical'),
                ),
                ButtonSegment(
                  value: config.DownloadCollisionDto.saveAsNew,
                  label: Text('Save as new'),
                ),
              ],
              selected: {
                ?mode,
                if (mode == null && _loaded)
                  // Read failed/absent — the gate stands at Ask until a
                  // choice lands; saying that honestly beats a blank.
                  config.DownloadCollisionDto.ask,
              },
              emptySelectionAllowed: !_loaded,
              onSelectionChanged: mode == null
                  ? null
                  : (selection) {
                      if (selection.isEmpty) return;
                      state.setDownloadCollision(selection.first);
                    },
            ),
            Text(switch (mode) {
              config.DownloadCollisionDto.ask =>
                'Every collision opens a decision dialog when you '
                    'enqueue — nothing writes before you answer.',
              config.DownloadCollisionDto.skipIdentical =>
                'A file you already have (same size AND content hash) is '
                    'left alone; a same-name different file still asks.',
              config.DownloadCollisionDto.saveAsNew =>
                'Colliding names get the next free "name (N).ext" — never '
                    'overwrites anything.',
              null => 'Reading the saved setting…',
            }, style: theme.textTheme.bodySmall),
            if (state.configError != null)
              Text(
                state.configError!,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.error,
                ),
              ),
            // Nothing read back = the retry control, whether the failure
            // carried an error or came up empty.
            if (mode == null && _loaded)
              TextButton(
                onPressed: () => state.loadDownloadCollision(),
                child: const Text('Retry reading the setting'),
              ),
          ],
        ),
      ),
    );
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

/// T013 S2: B2 itself rejected the key (401 on authorize). The headline is
/// the law; the detail line keeps the exact B2 code for the record.
class _RejectedKeyCard extends StatelessWidget {
  const _RejectedKeyCard({required this.detail});
  final String detail;

  @override
  Widget build(BuildContext context) {
    return _NoticeCard(
      text:
          'That key was rejected. '
          'Re-copy it from the Backblaze website.\n'
          '$detail',
      error: true,
      icon: Icons.key_off_outlined,
    );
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

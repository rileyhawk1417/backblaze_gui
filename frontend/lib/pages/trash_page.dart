import 'package:flutter/material.dart';

import '../src/rust/api/trash_surface.dart' as trash;
import '../state/app_state.dart';
import '../util/format.dart';
import '../widgets/verb_dialogs.dart';
import '../widgets/version_history.dart';

/// T028 slice 4 — the Trash page (the 5th rail destination).
///
/// The recycle bin IS version management: this page walks the live
/// `trash/` prefix (architecture B — trash is a key prefix + a bucket
/// lifecycle rule), names every parked copy honestly (≈ timestamps,
/// never guaranteed), and offers the three verbs: Restore (copy tier —
/// nothing is destroyed), Permanently delete… (the trash key's whole
/// stack dies now; the T017 two-step component), and Empty trash… (one
/// perm-delete job per listed key; refuses truncated walks loud under
/// the bridge anyway).
///
/// Truncation keeps the honesty law: a `truncated` walk disables Empty
/// with a caption — a half-seen trash never silently empties.
class TrashPage extends StatefulWidget {
  const TrashPage({super.key});

  @override
  State<TrashPage> createState() => _TrashPageState();
}

class _TrashPageState extends State<TrashPage> {
  String? _bucketId;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Default to the storage-selected bucket, else the first visible one;
    // the walk is manual/refresh (no cache) and fires once per pick.
    if (_bucketId == null) {
      final state = AppStateScope.of(context, listen: false);
      final buckets = state.buckets;
      if (buckets.isNotEmpty) {
        _bucketId = state.selectedBucket?.bucketId ?? buckets.first.bucketId;
        state.loadTrash(bucketId: _bucketId!);
      }
    }
  }

  Future<void> _reload() async {
    final bucketId = _bucketId;
    if (bucketId == null) return;
    await AppStateScope.of(context, listen: false).loadTrash(bucketId: bucketId);
  }

  void _onBucketChanged(String? bucketId, AppState state) {
    if (bucketId == null || bucketId == _bucketId) return;
    setState(() => _bucketId = bucketId);
    state.loadTrash(bucketId: bucketId);
  }

  String _bucketName(AppState state) {
    if (_bucketId == null) return '';
    for (final b in state.buckets) {
      if (b.bucketId == _bucketId) return b.bucketName;
    }
    return _bucketId!;
  }

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    final theme = Theme.of(context);
    final items = state.trashItems;
    final truncated = state.trashTruncated;
    final parkedBytes = items.fold<BigInt>(
      BigInt.zero,
      (acc, i) => acc + i.headBytes,
    );
    final emptyEnabled =
        _bucketId != null &&
        items.isNotEmpty &&
        !truncated &&
        !state.trashLoading;
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 760),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.all(24).copyWith(bottom: 0),
              child: Row(
                children: [
                  Text('Trash', style: theme.textTheme.titleLarge),
                  const SizedBox(width: 12),
                  Expanded(
                    child: DropdownButton<String>(
                      value: _bucketId,
                      isDense: true,
                      isExpanded: true,
                      hint: const Text('(pick a bucket)'),
                      items: [
                        for (final b in state.buckets)
                          DropdownMenuItem(
                            value: b.bucketId,
                            child: Text(b.bucketName, overflow: TextOverflow.ellipsis),
                          ),
                      ],
                      onChanged: (v) => _onBucketChanged(v, state),
                    ),
                  ),
                  IconButton(
                    tooltip: 'Re-walk the trash',
                    onPressed: state.trashLoading ? null : _reload,
                    icon: const Icon(Icons.refresh),
                  ),
                  const SizedBox(width: 8),
                  FilledButton.icon(
                    style: FilledButton.styleFrom(
                      backgroundColor: theme.colorScheme.error,
                    ),
                    onPressed: emptyEnabled
                        ? () => showEmptyTrashConfirm(
                            context,
                            bucketName: _bucketName(state),
                            bucketId: _bucketId!,
                            count: items.length,
                            bytes: parkedBytes,
                            onConfirm: () => state.emptyTrash(
                              bucketId: _bucketId!,
                            ),
                          )
                        : null,
                    icon: const Icon(Icons.delete_forever_outlined),
                    label: const Text('Empty trash…', overflow: TextOverflow.fade, softWrap: false),
                  ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(24).copyWith(bottom: 0),
              child: Text(
                state.trashLoading
                    ? 'Walking the trash prefix…'
                    : items.isEmpty
                    ? 'Trash is empty — every trash copy purges itself '
                          '~8 days after it arrives; times are \u2248, not '
                          'guaranteed.'
                    : '${items.length} item${items.length == 1 ? '' : 's'} · '
                          '\u2248${parkedBytes.prettyBytes()} parked',
                style: theme.textTheme.bodySmall,
              ),
            ),
            if (truncated)
              Padding(
                padding: const EdgeInsets.all(24).copyWith(bottom: 0),
                child: Text(
                  'First ${items.length} shown — the walk hit its page cap. '
                  'Empty trash refuses to run on a half-seen trash; narrow '
                  'or refresh if the earlier copies should be gone.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              ),
            if (state.trashError != null)
              Padding(
                padding: const EdgeInsets.all(24).copyWith(bottom: 0),
                child: Text(
                  state.trashError!,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              ),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.all(24).copyWith(top: 8),
                children: [
                  for (final item in items)
                    _TrashRow(
                      item: item,
                      state: state,
                      bucketId: _bucketId ?? '',
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// `≈ <date>` for a trash copy's purge: trashed ts + the full window
/// (1 hide day + 7 purge days ≈ 8 days). Absolute form — kept for the
/// typed-confirm step-2 sentence context; surfaces use
/// [relativePurgeWindow] for the row/subtitle honesty.
String trashPurgeDate(BigInt trashedMs) =>
    formatMonthDay(trashPurgeDateTime(trashedMs));

enum TrashVerb { restore, permDelete }

class _TrashRow extends StatelessWidget {
  const _TrashRow({
    required this.item,
    required this.state,
    required this.bucketId,
  });

  final trash.TrashItemDto item;
  final AppState state;
  final String bucketId;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final copies = item.rowCount == 1 ? '1 copy' : '${item.rowCount} copies';
    return Card(
      child: ListTile(
        leading: Icon(
          item.hidden
              ? Icons.visibility_off_outlined
              : Icons.delete_outlined,
          semanticLabel: item.hidden
              ? 'hidden trash copy — still restores'
              : 'parked trash copy',
        ),
        title: Text(item.originalKey, overflow: TextOverflow.ellipsis),
        subtitle: Text(
          'trashed ≈ ${item.headUploadTimestampMs.prettyTimestampMs()} · '
          'purges ≈ '
          '${relativePurgeWindow(trashPurgeDateTime(item.headUploadTimestampMs))} · '
          '${item.headBytes.prettyBytes()} · $copies'
          '${item.hidden ? ' · hidden marker' : ''}',
          style: theme.textTheme.bodySmall,
        ),
        trailing: PopupMenuButton<TrashVerb>(
          tooltip: 'Trash actions',
          onSelected: (verb) => _onVerb(context, verb),
          itemBuilder: (context) => const [
            PopupMenuItem(value: TrashVerb.restore, child: Text('Restore…')),
            PopupMenuItem(
              value: TrashVerb.permDelete,
              child: Text('Permanently delete…'),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _onVerb(BuildContext context, TrashVerb verb) async {
    if (bucketId.isEmpty) return; // picker never resolved — verbs inert.
    switch (verb) {
      case TrashVerb.restore:
        await showRestoreTrashConfirm(
          context,
          originalKey: item.originalKey,
          // Near-deadline acknowledge (T028 s4 polish): the truth of how
          // soon this copy purges rides the trashed timestamp + window.
          purgeAt: trashPurgeDateTime(item.headUploadTimestampMs),
          onConfirm: () => state.restoreFromTrash(
            bucketId: bucketId,
            trashKey: 'trash/${item.originalKey}',
            trashFileId: item.headFileId,
          ),
        );
      case TrashVerb.permDelete:
        await showPermDeleteConfirm(
          context,
          key: 'trash/${item.originalKey}',
          count: item.rowCount,
          markers: item.hidden ? 1 : 0,
          bytes: item.headBytes,
          onConfirm: () => state.deleteKeyPermanently(
            bucketId: bucketId,
            key: 'trash/${item.originalKey}',
          ),
        );
    }
  }
}

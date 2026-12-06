import 'package:flutter/material.dart';

import '../src/rust/api/versions_surface.dart' as versions;
import '../util/format.dart';

/// T017 UI slice — the shared version-history component family, wired to
/// the live `versions_surface` walk (no cache — version stacks change with
/// every upload/copy/delete).
///
/// Concept A (row-expansion), picked by the user in the POC pass: tapping a
/// version row expands it inline into that version's details + its verbs.
/// The locked language laws ride verbatim:
///   * restore NEVER overrides — it copies the chosen content in as a NEW
///     version and names the surviving current head; a version whose
///     content already IS the current content disables restore;
///   * hide markers are DATA — they render honestly (strikethrough, no
///     guessing) with an explicit remove-marker verb;
///   * permanent delete is a TWO-STEP confirm naming the exact key, the
///     version count, and the real bytes back — shared verbatim with the
///     T016 storage-row verb;
///   * a truncated walk surfaces a loud banner (T014 law), never a silent
///     partial stack.
///
/// Ops are injected ([VersionHistoryOps]) so the whole family tests
/// offline; [AppState] supplies the production impls.
class VersionHistoryOps {
  const VersionHistoryOps({
    required this.onRestore,
    required this.onUnhide,
    required this.onDeleteKeyPermanently,
  });

  /// Copy one version back onto its key as a NEW version (engine CopyMove,
  /// pure-copy law). Returns true when the job was enqueued.
  final Future<bool> Function(String versionFileId) onRestore;

  /// Delete the key's newest hide marker (b2 unhide semantics).
  final Future<bool> Function() onUnhide;

  /// Permanent delete of the whole key (frozen-plan engine job).
  final Future<bool> Function() onDeleteKeyPermanently;
}

/// Opens the version-history dialog for one key. [loader] performs the
/// live walk (production: [AppState.listFileVersions]; tests: fakes); a
/// null result carries the loud error into the dialog body.
Future<void> showVersionHistoryDialog(
  BuildContext context, {
  required String bucketName,
  required String key,
  required Future<versions.VersionListingDto?> Function() loader,
  required VersionHistoryOps ops,
}) {
  return showDialog<void>(
    context: context,
    builder: (_) => VersionHistoryDialog(
      bucketName: bucketName,
      historyKey: key,
      loader: loader,
      ops: ops,
    ),
  );
}

class VersionHistoryDialog extends StatefulWidget {
  const VersionHistoryDialog({
    super.key,
    required this.historyKey,
    required this.bucketName,
    required this.loader,
    required this.ops,
  });

  /// The verbatim key this history is walked for (transfer truth — the
  /// header renders the live listing's key once it loads).
  final String historyKey;
  final String bucketName;
  final Future<versions.VersionListingDto?> Function() loader;
  final VersionHistoryOps ops;

  @override
  State<VersionHistoryDialog> createState() => _VersionHistoryDialogState();
}

class _VersionHistoryDialogState extends State<VersionHistoryDialog> {
  versions.VersionListingDto? _listing;
  String? _error;
  bool _loading = true;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  Future<void> _reload() async {
    versions.VersionListingDto? listing;
    String? error;
    try {
      listing = await widget.loader();
      error = listing == null ? 'could not load this version history' : null;
    } catch (e) {
      error = e.toString();
    }
    if (!mounted) return;
    setState(() {
      _listing = listing;
      _error = error;
      _loading = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    // Standard dialog shell (same route family as verb dialogs) with a
    // bounded content box — the concept-A list scrolls inside it.
    return AlertDialog(
      contentPadding: EdgeInsets.zero,
      content: SizedBox(
        width: 620,
        child: _loading
            ? const Center(child: CircularProgressIndicator())
            : VersionHistoryContent(
                listing: _listing,
                error: _error,
                historyKey: widget.historyKey,
                onReload: _reload,
                ops: widget.ops,
                dialogContext: context,
                listMaxHeight: 420,
              ),
      ),
    );
  }
}

class VersionHistoryContent extends StatefulWidget {
  const VersionHistoryContent({
    super.key,
    required this.listing,
    required this.error,
    required this.historyKey,
    required this.onReload,
    required this.ops,
    this.dialogContext,
    this.listMaxHeight = 1000,
  });

  final versions.VersionListingDto? listing;
  final String? error;

  /// The verbatim key the history is walked for — the header shows the
  /// live listing's key once present, else this.
  final String historyKey;
  final VoidCallback onReload;
  final VersionHistoryOps ops;

  /// Present when the content lives inside a showDialog — closing from the
  /// verb confirmations pops this, not the page.
  final BuildContext? dialogContext;

  /// Cap for the scrollable rows area — the dialog host passes its fixed
  /// budget; embedded hosts leave the default.
  final double listMaxHeight;

  @override
  State<VersionHistoryContent> createState() => VersionHistoryContentState();
}

class VersionHistoryContentState extends State<VersionHistoryContent> {
  String? openRowId;
  bool _busy = false;

  /// The name's newest row — a delete marker row means the name is hidden
  /// right now (markers are DATA: the newest row is the name's state).
  versions.VersionRowDto? get _newest =>
      widget.listing == null || widget.listing!.rows.isEmpty
      ? null
      : widget.listing!.rows.first;

  bool get _nameHidden => _newest?.deleteMarker == true;

  /// The newest non-marker row — the content b2 would serve today (only
  /// meaningful when the name is NOT hidden).
  versions.VersionRowDto? get _headContent {
    for (final row
        in widget.listing?.rows ?? const <versions.VersionRowDto>[]) {
      if (!row.deleteMarker) return row;
    }
    return null;
  }

  bool alreadyCurrent(versions.VersionRowDto row) {
    final head = _headContent;
    return !_nameHidden &&
        head != null &&
        !row.deleteMarker &&
        row.contentSha1 == head.contentSha1;
  }

  BigInt get _storedBytes => (widget.listing?.rows ?? const [])
      .where((r) => !r.deleteMarker)
      .fold<BigInt>(BigInt.zero, (acc, r) => acc + r.contentLength);

  void toggleRow(String fileId) =>
      setState(() => openRowId = openRowId == fileId ? null : fileId);

  void close() {
    final ctx = widget.dialogContext ?? context;
    Navigator.of(ctx).maybePop();
  }

  Future<void> runOp({
    required String queuedMessage,
    required Future<bool> Function() op,
  }) async {
    setState(() => _busy = true);
    final ok = await op();
    if (!mounted) return;
    setState(() {
      _busy = false;
      // The ops surface loud errors through the page banners; the dialog
      // keeps its own honest status either way.
    });
    if (!ok) {
      widget.onReload();
      return;
    }
    // Accumulation/re-listing truth: the panel re-walks so the next render
    // is the wire's truth (the queuedMessage explains the lag when a
    // server-side copy is still in flight).
    widget.onReload();
    ScaffoldMessenger.maybeOf(
      context,
    )?.showSnackBar(SnackBar(content: Text(queuedMessage)));
  }

  void confirmRestore(BuildContext context, versions.VersionRowDto row) {
    final head = _headContent;
    final wasCurrent = alreadyCurrent(row);
    showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Restore this file version'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'Copies the ${row.uploadTimestamp.prettyTimestampMs()} version '
              '(${row.contentLength.prettyBytes()}) back in as a NEW '
              'version of "${row.key}".',
            ),
            const SizedBox(height: 8),
            if (head != null && !wasCurrent)
              Text(
                'The current version (${head.uploadTimestamp.prettyTimestampMs()}, '
                '${head.contentLength.prettyBytes()}) stays untouched — '
                'restoring never removes anything.',
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: wasCurrent || _busy
                ? null
                : () {
                    Navigator.pop(dialogContext);
                    runOp(
                      queuedMessage:
                          'Restore queued — the copy lands as a '
                          'new version when it completes.',
                      op: () => widget.ops.onRestore(row.fileId),
                    );
                  },
            child: const Text('Restore'),
          ),
        ],
      ),
    );
  }

  void confirmUnhide(BuildContext context) {
    showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Remove hide marker'),
        content: const Text(
          'Removes the hide marker on this version — it '
          'becomes visible again. Nothing else on the file changes.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: _busy
                ? null
                : () {
                    Navigator.pop(dialogContext);
                    runOp(
                      queuedMessage:
                          'Hide marker removed — the name lists '
                          'again.',
                      op: widget.ops.onUnhide,
                    );
                  },
            child: const Text('Remove hide marker'),
          ),
        ],
      ),
    );
  }

  void confirmPermDelete(BuildContext context) {
    final listing = widget.listing;
    if (listing == null || listing.rows.isEmpty) return;
    showPermDeleteConfirm(
      context,
      key: listing.key,
      count: listing.rows.length,
      markers: listing.rows.where((r) => r.deleteMarker).length,
      bytes: _storedBytes,
      parentDialogContext: widget.dialogContext,
      onConfirm: () => widget.ops.onDeleteKeyPermanently(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final listing = widget.listing;
    final rows = listing?.rows ?? const <versions.VersionRowDto>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 18, 12, 0),
          child: Row(
            children: [
              const Icon(Icons.history),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Version history — ${listing?.key ?? widget.historyKey}',
                      style: theme.textTheme.titleMedium,
                    ),
                    Text(
                      '${rows.length} versions · newest first · '
                      '${_storedBytes.prettyBytes()} stored',
                      style: theme.textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
              IconButton(
                tooltip: 'Close',
                icon: const Icon(Icons.close),
                onPressed: close,
              ),
            ],
          ),
        ),
        if (listing != null && listing.truncated)
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 10, 20, 0),
            child: WalkTruncationBanner(count: rows.length),
          ),
        const Divider(height: 24),
        if (widget.error != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 24),
            child: Text(
              widget.error!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          )
        else if (rows.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 48),
            child: Center(
              child: Text(
                '0 versions — this key is gone from the bucket '
                '(the deletion landed)',
                style: theme.textTheme.bodyMedium,
                textAlign: TextAlign.center,
              ),
            ),
          )
        else
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: widget.listMaxHeight),
            child: ListView(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              children: [
                for (final row in rows)
                  VersionRowCard(
                    row: row,
                    open: openRowId == row.fileId,
                    isHeadContent: identical(headContentOrNull(), row),
                    onToggle: () => toggleRow(row.fileId),
                    contentState: this,
                  ),
              ],
            ),
          ),
        if (rows.isNotEmpty) ...[
          const Divider(height: 24),
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
            child: _PermDeleteFooter(contentState: this, theme: theme),
          ),
        ],
      ],
    );
  }

  versions.VersionRowDto? headContentOrNull() => _headContent;
}

/// Concept A row: tap → inline expansion carrying the details + verbs.
class VersionRowCard extends StatelessWidget {
  const VersionRowCard({
    super.key,
    required this.row,
    required this.open,
    required this.isHeadContent,
    required this.onToggle,
    required this.contentState,
  });

  final versions.VersionRowDto row;
  final bool open;
  final bool isHeadContent;
  final VoidCallback onToggle;
  final VersionHistoryContentState contentState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final nameHidden = contentState._nameHidden;
    return Card(
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        children: [
          InkWell(
            borderRadius: BorderRadius.circular(12),
            onTap: onToggle,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              child: Row(
                children: [
                  Icon(
                    row.deleteMarker
                        ? Icons.visibility_off_outlined
                        : Icons.insert_drive_file_outlined,
                    size: 20,
                  ),
                  const SizedBox(width: 10),
                  Text(
                    row.uploadTimestamp.prettyTimestampMs(),
                    style: theme.textTheme.bodyMedium?.copyWith(
                      decoration: row.deleteMarker
                          ? TextDecoration.lineThrough
                          : null,
                    ),
                  ),
                  const SizedBox(width: 10),
                  Text(
                    row.contentLength.prettyBytes(),
                    style: theme.textTheme.bodySmall,
                  ),
                  const Spacer(),
                  if (isHeadContent && !nameHidden)
                    const _Pill(label: 'current', color: Colors.green),
                  if (row.deleteMarker)
                    const _Pill(label: 'hidden', color: Colors.orange),
                  Icon(open ? Icons.expand_less : Icons.expand_more, size: 20),
                ],
              ),
            ),
          ),
          if (open)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
              child: VersionDetailsList(row: row, contentState: contentState),
            ),
        ],
      ),
    );
  }
}

/// The expanded details + verbs for one row (the verbatim action is
/// rendered — never guessed).
class VersionDetailsList extends StatelessWidget {
  const VersionDetailsList({
    super.key,
    required this.row,
    required this.contentState,
  });

  final versions.VersionRowDto row;
  final VersionHistoryContentState contentState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final current = contentState.alreadyCurrent(row);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Version details', style: theme.textTheme.titleSmall),
        const SizedBox(height: 6),
        infoRow(theme, 'File id', row.fileId),
        infoRow(theme, 'Uploaded', row.uploadTimestamp.prettyTimestampMs()),
        infoRow(theme, 'Size', row.contentLength.prettyBytes()),
        infoRow(theme, 'Content sha1', row.contentSha1),
        infoRow(theme, 'Type', row.contentType),
        if (row.action != null) infoRow(theme, 'Action', row.action!),
        if (current)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(
              "This version's content is already the current content — "
              'restoring would add a byte-identical copy.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.outline,
              ),
            ),
          ),
        const SizedBox(height: 10),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            FilledButton.tonalIcon(
              onPressed: current || row.deleteMarker || contentState._busy
                  ? null
                  : () => contentState.confirmRestore(context, row),
              icon: const Icon(Icons.restore),
              label: const Text('Restore this file version'),
            ),
            if (row.deleteMarker)
              OutlinedButton.icon(
                onPressed: contentState._busy
                    ? null
                    : () => contentState.confirmUnhide(context),
                icon: const Icon(Icons.visibility_outlined),
                label: const Text('Remove hide marker'),
              ),
          ],
        ),
      ],
    );
  }

  Widget infoRow(ThemeData theme, String label, String value) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 108,
            child: Text(label, style: theme.textTheme.bodySmall),
          ),
          Expanded(
            child: SelectableText(value, style: theme.textTheme.bodySmall),
          ),
        ],
      ),
    );
  }
}

class WalkTruncationBanner extends StatelessWidget {
  const WalkTruncationBanner({super.key, required this.count});

  final int count;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: theme.colorScheme.errorContainer,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Text(
        'Showing the newest $count versions — this walk hit the page cap. '
        'Older versions exist but are not listed here.',
        style: theme.textTheme.bodySmall,
      ),
    );
  }
}

class _PermDeleteFooter extends StatelessWidget {
  const _PermDeleteFooter({required this.contentState, required this.theme});

  final VersionHistoryContentState contentState;
  final ThemeData theme;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        OutlinedButton.icon(
          style: OutlinedButton.styleFrom(
            foregroundColor: theme.colorScheme.error,
            side: BorderSide(color: theme.colorScheme.error),
          ),
          onPressed: contentState._busy
              ? null
              : () => contentState.confirmPermDelete(context),
          icon: const Icon(Icons.delete_forever_outlined),
          label: const Text('Permanently delete all versions…'),
        ),
        const Spacer(),
        Flexible(
          child: Text(
            'browsing removes nothing — the verbs act on one version each',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.outline,
            ),
          ),
        ),
      ],
    );
  }
}

/// The shared two-step permanent-delete confirm — the T016 storage rows use
/// this exact flow too. Step 1 names the exact key, the version count and
/// the real bytes back; step 2 states the NO-undo language; confirming
/// pops [parentDialogContext] (the history dialog) when present.
Future<void> showPermDeleteConfirm(
  BuildContext context, {
  required String key,
  required int count,
  required int markers,
  required BigInt bytes,
  required Future<bool> Function() onConfirm,
  BuildContext? parentDialogContext,
}) {
  final markerLine = markers > 0
      ? ' Includes $markers hide marker row${markers == 1 ? '' : 's'} — '
            'deleting everything is what makes the name fully vanish.'
      : '';
  return showDialog<void>(
    context: context,
    builder: (step1Context) => AlertDialog(
      title: const Text('Permanently delete…'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('"$key"', style: const TextStyle(fontWeight: FontWeight.bold)),
          const SizedBox(height: 8),
          Text(
            '$count version${count == 1 ? '' : 's'} will be destroyed, '
            'together with their entire history. '
            'Frees about ${bytes.prettyBytes()}.$markerLine',
          ),
          const SizedBox(height: 8),
          const Text('Take a moment — this cannot be undone.'),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(step1Context),
          child: const Text('Cancel'),
        ),
        FilledButton.icon(
          style: FilledButton.styleFrom(
            backgroundColor: Theme.of(step1Context).colorScheme.error,
          ),
          onPressed: () {
            Navigator.pop(step1Context); // step 1 down…
            // Step 2 opens from the OUTER context — step1Context is
            // deactivated the moment the first pop lands.
            showDialog<void>(
              context: context,
              builder: (step2Context) => AlertDialog(
                title: Text('Permanently delete all $count versions'),
                content: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Deletes every version of "$key" from B2 — there '
                      'is NO undo and NO copy survives.',
                    ),
                    const SizedBox(height: 6),
                    Text(
                      'Frees about ${bytes.prettyBytes()}.',
                      style: TextStyle(
                        color: Theme.of(step2Context).colorScheme.error,
                      ),
                    ),
                  ],
                ),
                actions: [
                  TextButton(
                    onPressed: () => Navigator.pop(step2Context),
                    child: const Text('Cancel'),
                  ),
                  FilledButton.icon(
                    style: FilledButton.styleFrom(
                      backgroundColor: Theme.of(step2Context).colorScheme.error,
                    ),
                    onPressed: () {
                      Navigator.pop(step2Context);
                      onConfirm().then((ok) {
                        if (ok &&
                            parentDialogContext != null &&
                            parentDialogContext.mounted) {
                          Navigator.of(parentDialogContext).maybePop();
                        }
                      });
                    },
                    icon: const Icon(Icons.delete_forever_outlined),
                    label: Text('Permanently delete $count versions'),
                  ),
                ],
              ),
            );
          },
          icon: const Icon(Icons.arrow_forward),
          label: const Text('Review and confirm'),
        ),
      ],
    ),
  );
}

class _Pill extends StatelessWidget {
  const _Pill({required this.label, required this.color});

  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(
        border: Border.all(color: color),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Text(label, style: TextStyle(color: color, fontSize: 11)),
    );
  }
}

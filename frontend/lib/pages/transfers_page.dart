import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart' as fs;
import 'package:flutter/material.dart';

import '../src/rust/api/transfer_surface.dart' as transfer;
import '../state/app_state.dart';
import '../util/format.dart';

/// T012 slice 2 — the engine view. Attach-time snapshots + live deltas are
/// already reconciled in [AppState.jobs]; this page renders them and hands
/// operator intent (pause/cancel/requeue) to the engine. Enqueue happens
/// from the form here (upload needs a local path — that is disk truth only
/// the user owns) and via "download" rows from Storage later on. Shipped form
/// (2026-12-02 decision): the source file and destination directory come from
/// OS file pickers, the remote name is prefilled from the picked file and
/// stays editable, and content type / expected SHA1 moved into an advanced
/// section. The manual path text fields were test scaffold.
class TransfersPage extends StatefulWidget {
  const TransfersPage({super.key});

  @override
  State<TransfersPage> createState() => _TransfersPageState();
}

class _TransfersPageState extends State<TransfersPage> {
  final _fileName = TextEditingController();
  final _contentType = TextEditingController(text: 'application/octet-stream');
  final _expectedSha1 = TextEditingController();
  final _fileId = TextEditingController();
  String? _formError;
  String? _sourcePath;
  String? _destPath;

  /// T015 completion — 0 = Active (live queue), 1 = History (settled rows).
  /// Filtering is a VIEW concern only: engine events keep landing on the
  /// state maps either way (freshest-wins law), so switching back re-renders
  /// the exact current truth with no fighting, no dupes.
  int _segment = 0;

  @override
  void dispose() {
    for (final c in [_fileName, _contentType, _expectedSha1, _fileId]) {
      c.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    final theme = Theme.of(context);

    if (!state.isConnected) {
      return const Center(
        child: Text('Connect first — the engine rides the live session.'),
      );
    }

    final jobs = state.jobs.values.toList()
      ..sort((a, b) => a.jobId.compareTo(b.jobId));

    // T016 4c — batch children never render as flat job cards: membership
    // comes from the child pulls, and the freshest per-child state rides
    // the ordinary jobs map (live deltas).
    final batchIds = {
      for (final children in state.batchChildren.values)
        for (final child in children) child.jobId: true,
    };
    final standalone = [
      for (final job in jobs)
        if (!batchIds.containsKey(job.jobId)) job,
    ];

    return DropTarget(
      onDragDone: (details) {
        for (final file in details.files) {
          // T015 completion: a drop rides the OS-picker seams — folder =
          // destination pick, file = source pick, same form fields.
          applyDroppedPathToEnqueueForm(
            path: file.path,
            onSource: (p) => setState(() {
              _sourcePath = p;
              _fileName.text = _baseName(p);
              _formError = null;
            }),
            onDestination: (d) => setState(() {
              _destPath = d;
              _formError = null;
            }),
          );
        }
      },
      child: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          _SegmentChips(
            segment: _segment,
            onSelected: (sel) {
              setState(() => _segment = sel);
              if (sel == 1) state.refreshHistory();
            },
          ),
          const SizedBox(height: 12),
          if (state.engineError != null) _ErrorBanner(state: state),
          if (_segment == 1)
            _HistoryList(state: state)
          else ...[
            _EnqueueCard(
              state: state,
              fileName: _fileName,
              contentType: _contentType,
              expectedSha1: _expectedSha1,
              fileId: _fileId,
              sourcePath: _sourcePath,
              destPath: _destPath,
              formError: _formError,
              onFormError: (message) => setState(() => _formError = message),
              onPickSource: (picked) => setState(() {
                _sourcePath = picked.path;
                _fileName.text = remoteNameFromPick(picked) ?? _fileName.text;
                _formError = null;
              }),
              onPickDestination: (directory) => setState(() {
                _destPath = directory;
                _formError = null;
              }),
            ),
            const SizedBox(height: 12),
            if (state.batches.isNotEmpty)
              for (final entry in state.batches.entries)
                _BatchCard(
                  key: ValueKey('batch:${entry.key}'),
                  batch: entry.value,
                ),
            if (standalone.isEmpty && state.batches.isEmpty)
              Center(
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 32),
                  child: Text(
                    state.watching
                        ? 'No transfers yet.'
                        : 'Attaching to the engine…',
                    style: theme.textTheme.bodySmall,
                  ),
                ),
              )
            else
              for (final job in standalone)
                _JobCard(job: job, retryNote: state.retryNotes[job.jobId]),
          ],
        ],
      ),
    );
  }

  void clearFormError() => setState(() => _formError = null);
}

/// T015 completion: drops ride the OS-picker seams. A dropped folder is a
/// destination pick; a dropped file is a source pick (name prefilled) — the
/// SAME form fields the OS pickers write. Exposed for tests.
void applyDroppedPathToEnqueueForm({
  required String path,
  required void Function(String source) onSource,
  required void Function(String destination) onDestination,
}) {
  if (FileSystemEntity.isDirectorySync(path)) {
    onDestination(path);
  } else {
    onSource(path);
  }
}

/// T015 completion — the Active/History filter chip row. History load is
/// the state's lazy one-shot; switching chips never re-reads.
class _SegmentChips extends StatelessWidget {
  const _SegmentChips({required this.segment, required this.onSelected});

  final int segment;
  final void Function(int) onSelected;

  @override
  Widget build(BuildContext context) {
    return SegmentedButton<int>(
      segments: const [
        ButtonSegment(
          value: 0,
          label: Text('Active'),
          icon: Icon(Icons.swap_vert),
        ),
        ButtonSegment(
          value: 1,
          label: Text('History'),
          icon: Icon(Icons.history),
        ),
      ],
      selected: {segment},
      onSelectionChanged: (sel) => onSelected(sel.first),
    );
  }
}

/// Settled rows, newest first — data comes from the durable
/// `transfer_history` table via the state's one-shot read, NEVER the live
/// jobs map (law: the History view must not fight the engine stream).
class _HistoryList extends StatelessWidget {
  const _HistoryList({required this.state});

  final AppState state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    if (state.historyLoading && state.historyRows.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.symmetric(vertical: 32),
          child: Text('Loading history…'),
        ),
      );
    }
    if (state.historyRows.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 32),
          child: Text(
            'No settled transfers yet.',
            style: theme.textTheme.bodySmall,
          ),
        ),
      );
    }
    return Column(
      children: [
        for (final row in state.historyRows)
          _HistoryCard(key: ValueKey('hist:${row.jobId}'), row: row),
      ],
    );
  }
}

class _HistoryCard extends StatelessWidget {
  const _HistoryCard({super.key, required this.row});

  final transfer.TransferHistoryRowDto row;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final (outcomeLabel, outcomeColor) = switch (row.outcome) {
      'completed' => ('completed', Colors.green),
      'cancelled' => ('cancelled', Colors.orange),
      _ => ('failed', theme.colorScheme.error),
    };
    final name = row.remoteKey.isEmpty ? row.localPath : row.remoteKey;
    return Card(
      child: ListTile(
        dense: true,
        leading: Icon(
          row.kind == 'upload'
              ? Icons.upload_outlined
              : Icons.download_outlined,
        ),
        title: Row(
          children: [
            Expanded(child: Text(name, overflow: TextOverflow.ellipsis)),
            const SizedBox(width: 8),
            Chip(
              label: Text(outcomeLabel),
              labelStyle: TextStyle(color: outcomeColor, fontSize: 12),
              side: BorderSide(color: outcomeColor),
              visualDensity: VisualDensity.compact,
            ),
          ],
        ),
        subtitle: row.error == null
            ? Text(row.localPath, overflow: TextOverflow.ellipsis)
            : Text(
                row.error!,
                style: TextStyle(color: theme.colorScheme.error),
                overflow: TextOverflow.ellipsis,
                maxLines: 2,
              ),
        trailing: Text(row.totalBytes.prettyBytes()),
      ),
    );
  }
}

/// Pure helpers exposed for tests: picker result → form value mapping.
/// `null` means the picker was cancelled — the current value is kept.
String? remoteNameFromPick(fs.XFile? picked) => picked?.name;

String? sourcePathFromPick(fs.XFile? picked) => picked?.path;

/// Download output path: the picked directory + the remote file's base
/// name. B2 object names are always `/`-separated, even on Windows hosts;
/// local joining uses [Platform.pathSeparator].
String? destinationFor(String? pickedDirectory, String remoteName) {
  final dir = pickedDirectory;
  if (dir == null || dir.isEmpty) return null;
  final base = remoteName.split('/').last;
  final sep = dir.endsWith(Platform.pathSeparator)
      ? ''
      : Platform.pathSeparator;
  return '$dir$sep$base';
}

/// Local base name of a picked path (display only).
String _baseName(String path) => path.split(Platform.pathSeparator).last;

class _ErrorBanner extends StatelessWidget {
  const _ErrorBanner({required this.state});

  final AppState state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      color: theme.colorScheme.errorContainer,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Row(
          children: [
            Icon(
              Icons.warning_amber_outlined,
              color: theme.colorScheme.onErrorContainer,
            ),
            const SizedBox(width: 8),
            Expanded(child: Text(state.engineError!)),
            IconButton(
              icon: const Icon(Icons.refresh),
              tooltip: 'Re-sync (attach-time truth from the engine)',
              onPressed: state.resyncEngine,
            ),
          ],
        ),
      ),
    );
  }
}

class _EnqueueCard extends StatelessWidget {
  const _EnqueueCard({
    required this.state,
    required this.fileName,
    required this.contentType,
    required this.expectedSha1,
    required this.fileId,
    required this.sourcePath,
    required this.destPath,
    required this.onPickSource,
    required this.onPickDestination,
    required this.onFormError,
    this.formError,
  });

  final AppState state;
  final TextEditingController fileName;
  final TextEditingController contentType;
  final TextEditingController expectedSha1;
  final TextEditingController fileId;
  final String? sourcePath;
  final String? destPath;

  /// Fired with the OS-picked file; fire only when the user really picked
  /// one — a cancelled picker (null) must keep the current form state.
  final void Function(fs.XFile picked) onPickSource;
  final void Function(String directory) onPickDestination;
  final String? formError;
  final void Function(String message) onFormError;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final bucket = state.selectedBucket;

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Enqueue', style: theme.textTheme.titleSmall),
            const SizedBox(height: 8),
            Wrap(
              spacing: 12,
              runSpacing: 12,
              children: [
                SizedBox(
                  width: 340,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      FilledButton.tonalIcon(
                        icon: const Icon(Icons.file_open_outlined),
                        label: const Text('Choose file…'),
                        onPressed: () async {
                          final picked = await fs.openFile();
                          if (picked != null) onPickSource(picked);
                        },
                      ),
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: Text(
                          sourcePath == null
                              ? 'No file chosen'
                              : 'Source: ${_baseName(sourcePath!)}',
                          style: theme.textTheme.bodySmall,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                ),
                SizedBox(
                  width: 260,
                  child: TextField(
                    controller: fileName,
                    decoration: const InputDecoration(
                      labelText: 'Remote file name (prefilled from pick)',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 340,
                  child: ExpansionTile(
                    tilePadding: EdgeInsets.zero,
                    childrenPadding: const EdgeInsets.only(bottom: 8),
                    title: const Text('Advanced — content type & SHA1'),
                    children: [
                      TextField(
                        controller: contentType,
                        decoration: const InputDecoration(
                          labelText: 'Content type',
                          isDense: true,
                        ),
                      ),
                      const SizedBox(height: 8),
                      TextField(
                        controller: expectedSha1,
                        decoration: const InputDecoration(
                          labelText: 'Expected SHA1 (optional)',
                          isDense: true,
                        ),
                      ),
                    ],
                  ),
                ),
                FilledButton.icon(
                  icon: const Icon(Icons.upload_outlined),
                  label: Text(
                    bucket == null
                        ? 'Upload — pick a bucket first'
                        : 'Upload → ${bucket.bucketName}',
                  ),
                  onPressed: bucket == null ? null : _upload,
                ),
                const SizedBox(width: 12),
                SizedBox(
                  width: 300,
                  child: TextField(
                    controller: fileId,
                    decoration: const InputDecoration(
                      labelText:
                          'Download: file id (4_z…) — copy from Storage row',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 300,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      OutlinedButton.icon(
                        icon: const Icon(Icons.folder_open_outlined),
                        label: const Text('Choose folder…'),
                        onPressed: () async {
                          final directory = await fs.getDirectoryPath();
                          if (directory != null) onPickDestination(directory);
                        },
                      ),
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: Text(
                          destPath == null
                              ? 'Destination: memory only'
                              : 'Destination: $destPath',
                          style: theme.textTheme.bodySmall,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                ),
                OutlinedButton.icon(
                  icon: const Icon(Icons.download_outlined),
                  label: const Text('Download'),
                  onPressed: _download,
                ),
              ],
            ),
            if (formError != null) ...[
              const SizedBox(height: 8),
              Text(
                formError!,
                style: TextStyle(color: theme.colorScheme.error),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Future<void> _upload() async {
    final bucket = state.selectedBucket!;
    final path = sourcePath;
    if (path == null || path.isEmpty) {
      onFormError('Choose a source file first.');
      return;
    }
    final name = fileName.text.trim();
    if (name.isEmpty) {
      onFormError('Remote file name is required.');
      return;
    }
    await state.enqueueUpload(
      bucketId: bucket.bucketId,
      fileName: name,
      contentType: contentType.text.trim(),
      sourcePath: path,
      expectedSha1: _sha1OrNull(),
    );
  }

  Future<void> _download() async {
    final id = fileId.text.trim();
    if (id.isEmpty) {
      onFormError('File id is required for download.');
      return;
    }
    if (state.selectedBucket == null) {
      onFormError('Select a bucket first — downloads record their bucket.');
      return;
    }
    // T004 integrity law: the listing-provided digest verifies the download.
    // Rows the user copied give us the sha1 via the Storage page lookup;
    // manual ids fall back to 'none' (trust me — a dev form).
    final row = state.files.where((f) => f.fileId == id).firstOrNull;
    final remoteName = row?.fileName ?? id;
    await state.enqueueDownload(
      bucketId: state.selectedBucket!.bucketId,
      fileId: id,
      fileName: remoteName,
      expectedSha1: row?.contentSha1 ?? _sha1OrNull() ?? 'none',
      // A picked directory becomes `<dir>/<remote base name>`; no pick
      // keeps the download memory-only.
      destination: destinationFor(destPath, remoteName),
    );
  }

  String? _sha1OrNull() {
    final text = expectedSha1.text.trim();
    return text.isEmpty ? null : text;
  }
}

class _JobCard extends StatelessWidget {
  const _JobCard({required this.job, this.retryNote});

  final transfer.JobSnapshotDto job;
  final String? retryNote;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final state = AppStateScope.of(context, listen: false);
    final total = job.bytesTotal;
    final done = job.bytesDone;
    // Percent in exact BigInt math, then scaled for the bar — no double
    // division of the raw u64s (numbers law respected end to end).
    final percent = total > BigInt.zero
        ? ((done * BigInt.from(100)) ~/ total).toInt().clamp(0, 100)
        : null;

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(
                  job.kind == transfer.JobKindDto.upload
                      ? Icons.upload_outlined
                      : Icons.download_outlined,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    job.name,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.titleSmall,
                  ),
                ),
                _StateChip(state: job.state),
              ],
            ),
            const SizedBox(height: 6),
            Text(
              '#${job.jobId} · ${done.prettyBytes()}'
              '${total > BigInt.zero ? ' of ${total.prettyBytes()}' : ''}'
              ' · ${job.attempts} attempt${job.attempts == 1 ? '' : 's'}',
              style: theme.textTheme.bodySmall,
            ),
            if (percent != null && job.state != transfer.JobStateDto.done) ...[
              const SizedBox(height: 6),
              LinearProgressIndicator(value: percent / 100),
            ],
            if (retryNote != null) ...[
              const SizedBox(height: 4),
              Text(
                retryNote!,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: Colors.orange.shade700,
                ),
              ),
            ],
            if (job.outcome is transfer.JobOutcomeDto_Failed) ...[
              const SizedBox(height: 4),
              Text(
                (job.outcome as transfer.JobOutcomeDto_Failed).message,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.error,
                ),
              ),
            ],
            const SizedBox(height: 6),
            Wrap(
              children: [
                if (job.state == transfer.JobStateDto.running ||
                    job.state == transfer.JobStateDto.queued)
                  TextButton.icon(
                    icon: const Icon(Icons.pause_outlined),
                    label: const Text('Pause'),
                    onPressed: () => state.pauseJob(job.jobId),
                  ),
                if (job.state == transfer.JobStateDto.paused)
                  TextButton.icon(
                    icon: const Icon(Icons.play_arrow_outlined),
                    label: const Text('Resume'),
                    onPressed: () => state.resumeJob(job.jobId),
                  ),
                if (job.state != transfer.JobStateDto.done &&
                    job.state != transfer.JobStateDto.failed)
                  TextButton.icon(
                    icon: const Icon(Icons.cancel_outlined),
                    label: const Text('Cancel'),
                    onPressed: () => state.cancelJob(job.jobId),
                  ),
                if (job.state == transfer.JobStateDto.failed)
                  TextButton.icon(
                    icon: const Icon(Icons.replay_outlined),
                    label: const Text('Requeue'),
                    onPressed: () => state.requeueJob(job.jobId),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// T016 4c — a batch row (collapsed by default: status pill + aggregate
/// bar + one counts line + controls). Expanding shows the live per-child
/// rows sorted running → waiting → failed, with done children folded into
/// a "N done above" expander. Children render from the freshest snapshot
/// available ([AppState.jobs] wins over the pulled membership copy — the
/// event tail keeps it live).
class _BatchCard extends StatefulWidget {
  const _BatchCard({super.key, required this.batch});

  final transfer.BatchSnapshotDto batch;

  @override
  State<_BatchCard> createState() => _BatchCardState();
}

class _BatchCardState extends State<_BatchCard> {
  bool _expanded = false;
  bool _showDone = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final state = AppStateScope.of(context, listen: true);
    final batch = widget.batch;
    final children = state.batchChildren[batch.batchId] ?? const [];
    // Freshest wins: engine events update `jobs`; the pulled membership
    // only supplies identity (and a fallback before events arrive).
    final live = [
      for (final child in children) state.jobs[child.jobId] ?? child,
    ];

    final total = batch.bytesTotal;
    final done = batch.bytesDone;
    final percent = total > BigInt.zero
        ? ((done * BigInt.from(100)) ~/ total).toInt().clamp(0, 100)
        : null;
    final doneCount = live
        .where((c) => c.state == transfer.JobStateDto.done)
        .length;
    final failedCount = live
        .where((c) => c.state == transfer.JobStateDto.failed)
        .length;
    final countsLine =
        '${doneCount > 0 ? '$doneCount done · ' : ''}'
        '${failedCount > 0 ? '$failedCount failed · ' : ''}'
        '${live.length} file${live.length == 1 ? '' : 's'} · '
        '${done.prettyBytes()}'
        '${total > BigInt.zero ? ' of ${total.prettyBytes()}' : ''}';

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(_batchIcon(batch.kind)),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    batch.name,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.titleSmall,
                  ),
                ),
                _BatchStateChip(state: batch.state),
              ],
            ),
            const SizedBox(height: 6),
            Text(countsLine, style: theme.textTheme.bodySmall),
            if (percent != null &&
                batch.state != transfer.BatchStateDto.done &&
                batch.state != transfer.BatchStateDto.failed) ...[
              const SizedBox(height: 6),
              LinearProgressIndicator(value: percent / 100),
            ],
            const SizedBox(height: 6),
            Wrap(
              children: [
                if (batch.state == transfer.BatchStateDto.running ||
                    batch.state == transfer.BatchStateDto.queued)
                  TextButton.icon(
                    icon: const Icon(Icons.pause_outlined),
                    label: const Text('Pause'),
                    onPressed: () => state.pauseBatch(batch.batchId),
                  ),
                if (batch.state == transfer.BatchStateDto.paused)
                  TextButton.icon(
                    icon: const Icon(Icons.play_arrow_outlined),
                    label: const Text('Resume'),
                    onPressed: () => state.resumeBatch(batch.batchId),
                  ),
                if (batch.state == transfer.BatchStateDto.queued ||
                    batch.state == transfer.BatchStateDto.running)
                  TextButton.icon(
                    icon: const Icon(Icons.cancel_outlined),
                    label: const Text('Cancel'),
                    onPressed: () => state.cancelBatch(batch.batchId),
                  ),
                TextButton.icon(
                  icon: Icon(
                    _expanded
                        ? Icons.unfold_less_outlined
                        : Icons.unfold_more_outlined,
                  ),
                  label: Text(_expanded ? 'View less' : 'View more'),
                  onPressed: () => setState(() {
                    _expanded = !_expanded;
                    _showDone = false;
                  }),
                ),
              ],
            ),
            if (_expanded)
              _BatchChildren(
                children: live,
                batchId: batch.batchId,
                showDone: _showDone,
                onToggleDone: () => setState(() => _showDone = !_showDone),
              ),
            if (_expanded && batch.skipped.isNotEmpty)
              _BatchSkippedChildren(skipped: batch.skipped),
          ],
        ),
      ),
    );
  }

  IconData _batchIcon(transfer.BatchKindDto kind) => switch (kind) {
    transfer.BatchKindDto.directoryMove => Icons.drive_file_move_outlined,
    transfer.BatchKindDto.directoryCopy => Icons.copy_all_outlined,
    transfer.BatchKindDto.directoryUpload => Icons.upload_outlined,
    transfer.BatchKindDto.directoryDownload => Icons.download_outlined,
  };
}

/// Sort order running → waiting → failed (done folded behind the expander).
int _batchChildRank(transfer.JobStateDto state) => switch (state) {
  transfer.JobStateDto.running => 0,
  transfer.JobStateDto.pausing => 1,
  transfer.JobStateDto.paused => 1,
  transfer.JobStateDto.queued => 2,
  transfer.JobStateDto.cancelling => 2,
  transfer.JobStateDto.failed => 3,
  transfer.JobStateDto.done => 4,
};

/// T029 s4 — planned-download children the user skipped. They exist as NO
/// job row, so the expanded batch names them here: rel path (the same one
/// the dialog showed and the engine would have written) + would-have-landed
/// size. Collapsed, the count rides the batch name; expanded, per-child.
class _BatchSkippedChildren extends StatelessWidget {
  const _BatchSkippedChildren({required this.skipped});

  final List<transfer.BatchSkippedChildDto> skipped;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    // Same visibility cap law as children rows: 8 rows render, the rest are
    // counted honestly, never dropped silently.
    const cap = 8;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Divider(height: 16),
        Padding(
          padding: const EdgeInsets.only(bottom: 4),
          child: Text(
            '${skipped.length} skipped — nothing was downloaded for these '
            '(already in the destination)',
            style: theme.textTheme.bodySmall?.copyWith(
              fontWeight: FontWeight.w500,
            ),
          ),
        ),
        for (final child in skipped.take(cap))
          Padding(
            key: Key('batch-skipped:${child.relPath}'),
            padding: const EdgeInsets.symmetric(vertical: 3),
            child: Row(
              children: [
                const Icon(Icons.remove_circle_outline, size: 16),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    child.relPath,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall,
                  ),
                ),
                const SizedBox(width: 8),
                Text(
                  child.contentLength.prettyBytes(),
                  style: theme.textTheme.bodySmall,
                ),
              ],
            ),
          ),
        if (skipped.length > cap)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Text(
              '… and ${skipped.length - cap} more skipped',
              style: theme.textTheme.bodySmall,
            ),
          ),
      ],
    );
  }
}

class _BatchChildren extends StatelessWidget {
  const _BatchChildren({
    required this.children,
    required this.batchId,
    required this.showDone,
    required this.onToggleDone,
  });

  final List<transfer.JobSnapshotDto> children;
  final BigInt batchId;
  final bool showDone;
  final void Function() onToggleDone;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final state = AppStateScope.of(context, listen: false);
    final sorted = [...children]
      ..sort((a, b) {
        final byRank = _batchChildRank(
          a.state,
        ).compareTo(_batchChildRank(b.state));
        return byRank != 0 ? byRank : a.jobId.compareTo(b.jobId);
      });
    final active = sorted
        .where((c) => c.state != transfer.JobStateDto.done)
        .toList(growable: false);
    final doneCount = sorted.length - active.length;
    // Scroll cap: at most 8 non-done rows render; the rest are counted.
    const cap = 8;
    final visible = active.take(cap).toList(growable: false);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Divider(height: 16),
        if (doneCount > 0)
          InkWell(
            key: const Key('batch-show-done'),
            onTap: onToggleDone,
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: Row(
                children: [
                  Text(
                    '$doneCount done above',
                    style: theme.textTheme.bodySmall,
                  ),
                  Icon(
                    showDone ? Icons.expand_less : Icons.expand_more,
                    size: 18,
                  ),
                ],
              ),
            ),
          ),
        for (final child in (showDone ? sorted : visible))
          Padding(
            key: Key('batch-child:${child.jobId}'),
            padding: const EdgeInsets.symmetric(vertical: 3),
            child: Row(
              children: [
                Icon(switch (child.kind) {
                  transfer.JobKindDto.copy => Icons.copy_outlined,
                  transfer.JobKindDto.move => Icons.drive_file_move_outlined,
                  transfer.JobKindDto.upload => Icons.upload_outlined,
                  transfer.JobKindDto.download => Icons.download_outlined,
                  _ => Icons.delete_outlined,
                }, size: 16),
                const SizedBox(width: 8),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        child.name,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                      Text(
                        _childStage(child, theme),
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: child.state == transfer.JobStateDto.failed
                              ? theme.colorScheme.error
                              : null,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        if (!showDone && active.length > cap)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Text(
              '… and ${active.length - cap} more',
              style: theme.textTheme.bodySmall,
            ),
          ),
        if (failedCount > 0) ...[
          const SizedBox(height: 4),
          OutlinedButton.icon(
            key: const Key('batch-retry-failed'),
            icon: const Icon(Icons.replay_outlined),
            label: Text(
              'Retry failed…',
              style: theme.textTheme.bodySmall?.copyWith(
                color: failedCount > 0 ? theme.colorScheme.error : null,
              ),
            ),
            onPressed: () => state.retryBatchFailed(batchId),
          ),
        ],
      ],
    );
  }

  int get failedCount =>
      children.where((c) => c.state == transfer.JobStateDto.failed).length;
}

/// One stage line per child: verb + percent while byte-progress exists,
/// the plain state otherwise; failed children surface their sentence.
String _childStage(transfer.JobSnapshotDto child, ThemeData theme) {
  final verb = switch (child.kind) {
    transfer.JobKindDto.upload => 'uploading',
    transfer.JobKindDto.download => 'downloading',
    transfer.JobKindDto.copy => 'copying',
    transfer.JobKindDto.move => 'moving',
    _ => 'working',
  };
  return switch (child.state) {
    transfer.JobStateDto.queued => 'waiting',
    transfer.JobStateDto.running =>
      child.bytesTotal > BigInt.zero
          ? () {
              final percent =
                  ((child.bytesDone * BigInt.from(100)) ~/ child.bytesTotal)
                      .toInt()
                      .clamp(0, 100);
              return '$verb · $percent%';
            }()
          : verb,
    transfer.JobStateDto.pausing => 'pausing',
    transfer.JobStateDto.paused => 'paused',
    transfer.JobStateDto.cancelling => 'cancelling',
    transfer.JobStateDto.done => 'done',
    transfer.JobStateDto.failed =>
      (child.outcome is transfer.JobOutcomeDto_Failed)
          ? (child.outcome as transfer.JobOutcomeDto_Failed).message
          : 'failed',
  };
}

class _BatchStateChip extends StatelessWidget {
  const _BatchStateChip({required this.state});

  final transfer.BatchStateDto state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final (label, color) = switch (state) {
      transfer.BatchStateDto.queued => ('queued', Colors.blueGrey),
      transfer.BatchStateDto.running => ('running', Colors.green),
      transfer.BatchStateDto.paused => ('paused', Colors.orange),
      transfer.BatchStateDto.done => ('done', Colors.blue),
      transfer.BatchStateDto.failed => ('failed', theme.colorScheme.error),
    };
    return Chip(
      label: Text(label),
      labelStyle: TextStyle(color: color, fontSize: 12),
      side: BorderSide(color: color),
      visualDensity: VisualDensity.compact,
    );
  }
}

class _StateChip extends StatelessWidget {
  const _StateChip({required this.state});

  final transfer.JobStateDto state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final (label, color) = switch (state) {
      transfer.JobStateDto.queued => ('queued', Colors.blueGrey),
      transfer.JobStateDto.running => ('running', Colors.green),
      transfer.JobStateDto.pausing => ('pausing', Colors.orange),
      transfer.JobStateDto.paused => ('paused', Colors.orange),
      transfer.JobStateDto.cancelling => ('cancelling', Colors.deepOrange),
      transfer.JobStateDto.done => ('done', Colors.blue),
      transfer.JobStateDto.failed => ('failed', theme.colorScheme.error),
    };
    return Chip(
      label: Text(label),
      labelStyle: TextStyle(color: color, fontSize: 12),
      side: BorderSide(color: color),
      visualDensity: VisualDensity.compact,
    );
  }
}

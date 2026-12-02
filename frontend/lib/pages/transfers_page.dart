import 'dart:io';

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
      return const Center(child: Text('Connect first — the engine rides the live session.'));
    }

    final jobs = state.jobs.values.toList()..sort((a, b) => a.jobId.compareTo(b.jobId));

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        if (state.engineError != null) _ErrorBanner(state: state),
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
        if (jobs.isEmpty)
          Center(
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 32),
              child: Text(
                state.watching ? 'No transfers yet.' : 'Attaching to the engine…',
                style: theme.textTheme.bodySmall,
              ),
            ),
          )
        else
          for (final job in jobs) _JobCard(job: job, retryNote: state.retryNotes[job.jobId]),
      ],
    );
  }

  void clearFormError() => setState(() => _formError = null);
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
  final sep =
      dir.endsWith(Platform.pathSeparator) ? '' : Platform.pathSeparator;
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
        child: Row(children: [
          Icon(Icons.warning_amber_outlined, color: theme.colorScheme.onErrorContainer),
          const SizedBox(width: 8),
          Expanded(child: Text(state.engineError!)),
          IconButton(
            icon: const Icon(Icons.refresh),
            tooltip: 'Re-sync (attach-time truth from the engine)',
            onPressed: state.resyncEngine,
          ),
        ]),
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
                  label: Text(bucket == null
                      ? 'Upload — pick a bucket first'
                      : 'Upload → ${bucket.bucketName}'),
                  onPressed: bucket == null ? null : _upload,
                ),
                const SizedBox(width: 12),
                SizedBox(
                  width: 300,
                  child: TextField(
                    controller: fileId,
                    decoration: const InputDecoration(
                      labelText: 'Download: file id (4_z…) — copy from Storage row',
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
              Text(formError!, style: TextStyle(color: theme.colorScheme.error)),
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
            Row(children: [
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
            ]),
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
            Wrap(children: [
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
            ]),
          ],
        ),
      ),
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

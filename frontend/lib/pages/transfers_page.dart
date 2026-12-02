import 'package:flutter/material.dart';

import '../src/rust/api/transfer_surface.dart' as transfer;
import '../state/app_state.dart';
import '../util/format.dart';

/// T012 slice 2 — the engine view. Attach-time snapshots + live deltas are
/// already reconciled in [AppState.jobs]; this page renders them and hands
/// operator intent (pause/cancel/requeue) to the engine. Enqueue happens
/// from the form here (upload needs a local path — that is disk truth only
/// the user owns) and via "download" rows from Storage later on.
class TransfersPage extends StatefulWidget {
  const TransfersPage({super.key});

  @override
  State<TransfersPage> createState() => _TransfersPageState();
}

class _TransfersPageState extends State<TransfersPage> {
  final _sourcePath = TextEditingController();
  final _fileName = TextEditingController();
  final _contentType = TextEditingController(text: 'application/octet-stream');
  final _expectedSha1 = TextEditingController();
  final _fileId = TextEditingController();
  final _destPath = TextEditingController();
  String? _formError;

  @override
  void dispose() {
    for (final c in [_sourcePath, _fileName, _contentType, _expectedSha1, _fileId, _destPath]) {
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
          controllers: (
            sourcePath: _sourcePath,
            fileName: _fileName,
            contentType: _contentType,
            expectedSha1: _expectedSha1,
            fileId: _fileId,
            destPath: _destPath,
          ),
          formError: _formError,
          onFormError: (message) => setState(() => _formError = message),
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

typedef _FormControllers = ({
  TextEditingController sourcePath,
  TextEditingController fileName,
  TextEditingController contentType,
  TextEditingController expectedSha1,
  TextEditingController fileId,
  TextEditingController destPath,
});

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
    required this.controllers,
    required this.onFormError,
    this.formError,
  });

  final AppState state;
  final _FormControllers controllers;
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
                  child: TextField(
                    controller: controllers.sourcePath,
                    decoration: const InputDecoration(
                      labelText: 'Upload: source path (local, absolute)',
                      hintText: '/home/riley/pictures/big.tar',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 260,
                  child: TextField(
                    controller: controllers.fileName,
                    decoration: const InputDecoration(
                      labelText: 'Remote file name',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 240,
                  child: TextField(
                    controller: controllers.contentType,
                    decoration: const InputDecoration(
                      labelText: 'Content type',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 260,
                  child: TextField(
                    controller: controllers.expectedSha1,
                    decoration: const InputDecoration(
                      labelText: 'Expected SHA1 (optional)',
                      isDense: true,
                    ),
                  ),
                ),
                FilledButton.icon(
                  icon: const Icon(Icons.upload_outlined),
                  label: Text(bucket == null
                      ? 'Upload — pick a bucket first'
                      : 'Upload → ${bucket.bucketName}'),
                  onPressed: bucket == null ? null : () => _upload(context),
                ),
                const SizedBox(width: 12),
                SizedBox(
                  width: 300,
                  child: TextField(
                    controller: controllers.fileId,
                    decoration: const InputDecoration(
                      labelText: 'Download: file id (4_z…) — copy from Storage row',
                      isDense: true,
                    ),
                  ),
                ),
                SizedBox(
                  width: 300,
                  child: TextField(
                    controller: controllers.destPath,
                    decoration: const InputDecoration(
                      labelText: 'Destination path (empty = memory only)',
                      isDense: true,
                    ),
                  ),
                ),
                OutlinedButton.icon(
                  icon: const Icon(Icons.download_outlined),
                  label: const Text('Download'),
                  onPressed: () => _download(context),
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

  Future<void> _upload(BuildContext context) async {
    final bucket = state.selectedBucket!;
    final path = controllers.sourcePath.text.trim();
    if (path.isEmpty) {
      onFormError('Source path is required.');
      return;
    }
    if (controllers.fileName.text.trim().isEmpty) {
      onFormError('Remote file name is required.');
      return;
    }
    await state.enqueueUpload(
      bucketId: bucket.bucketId,
      fileName: controllers.fileName.text.trim(),
      contentType: controllers.contentType.text.trim(),
      sourcePath: path,
      expectedSha1: _sha1OrNull(),
    );
  }

  Future<void> _download(BuildContext context) async {
    final fileId = controllers.fileId.text.trim();
    if (fileId.isEmpty) {
      onFormError('File id is required for download.');
      return;
    }
    // T004 integrity law: the listing-provided digest verifies the download.
    // Rows the user copied give us the sha1 via the Storage page lookup;
    // manual ids fall back to 'none' (trust me — a dev form).
    final row = state.files.where((f) => f.fileId == fileId).firstOrNull;
    await state.enqueueDownload(
      fileId: fileId,
      fileName: row?.fileName ?? fileId,
      expectedSha1: row?.contentSha1 ?? _sha1OrNull() ?? 'none',
      destination: controllers.destPath.text.trim().isEmpty
          ? null
          : controllers.destPath.text.trim(),
    );
  }

  String? _sha1OrNull() {
    final text = controllers.expectedSha1.text.trim();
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

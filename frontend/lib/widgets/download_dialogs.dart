// T029 slice 2 — the single-file download confirm + the enqueue-time
// collision gate.
//
// Laws (locked 2026-12-08):
// - The collision decision happens AT ENQUEUE TIME, never mid-transfer —
//   a download whose destination question is unanswered holds no engine
//   slot and streams no bytes.
// - Skip-identical is byte-identical ONLY: size AND sha1, every file size
//   (no size-only band; only the LOCAL file gets hashed — B2 listings
//   carry contentSha1). Larger files show an honest "comparing local
//   copy…" while the streaming hash runs.
// - A same-name DIFFERENT file is a NEW question (save-as-new / overwrite
//   / cancel), never auto-skipped — in skip-identical mode too.
// - Overwrite is a REAL overwrite: the dialog names the exact file being
//   replaced (path + size + its content hash when known).
// - Save-as-new mints the next free `name (N).ext`; the minted name is
//   the job's display name so the transfer view tells the truth.
// - The per-download override defaults to the global gate mode and NEVER
//   writes the global setting.
// - Cancel at the gate leaves zero engine jobs and zero local writes.
// - Destination remembers-last (confirmed policy): persisted only after a
//   successful enqueue.

import 'dart:io';

import 'package:crypto/crypto.dart' as crypto;
import 'package:file_selector/file_selector.dart' as fs;
import 'package:flutter/material.dart';

import '../src/rust/api/config_surface.dart' as config;
import '../state/app_state.dart';
import '../util/format.dart';

/// Where the local file's identity decides skip vs. question: the honest
/// "comparing…" overlay shows while the streaming sha1 runs — for files
/// too small to take a beat it never appears. Display affordance only:
/// the identity decision itself ALWAYS uses the full hash (the
/// size-and-sha1-always law).
/// Files below this hash synchronously (nothing to overlap); at/above it
/// the hash streams under the comparing overlay.
const _comparingOverlayMinBytes = 4 * 1024 * 1024;

/// The three mode sentences, shared with the Downloads settings card so
/// the dialog and the card describe a mode with ONE voice.
String downloadCollisionSentence(config.DownloadCollisionDto mode) => switch (
      mode) {
      config.DownloadCollisionDto.ask =>
        'Every collision opens a decision dialog when you enqueue — nothing writes before you answer.',
      config.DownloadCollisionDto.skipIdentical =>
        'A file you already have (same size AND content hash) is left alone; a same-name different file still asks.',
      config.DownloadCollisionDto.saveAsNew =>
        'Colliding names get the next free "name (N).ext" — never overwrites anything.',
    };

String joinPath(String dir, String name) =>
    dir.endsWith('/') ? '$dir$name' : '$dir/$name';

/// The next free `name (N).ext` in [dir] — `1` counts up until the name is
/// actually free on disk (frozen-at-enqueue: whatever this returns is what
/// the engine will write, and the dialog shows it first).
String nextFreeName(String dir, String fileName) {
  final dot = fileName.lastIndexOf('.');
  final stem = dot > 0 ? fileName.substring(0, dot) : fileName;
  final ext = dot > 0 ? fileName.substring(dot) : '';
  var i = 1;
  while (File(joinPath(dir, '$stem ($i)$ext')).existsSync()) {
    i++;
  }
  return '$stem ($i)$ext';
}

/// A local file's identity for the skip decision: size + full sha1.
class LocalIdentity {
  const LocalIdentity({required this.size, required this.sha1});
  final int size;
  final String sha1;
}

/// Size + sha1 of the local file at [path], or null when nothing is there.
/// The identity contract is size AND full sha1 at EVERY size. Below the
/// comparing-overlay threshold the file is hashed synchronously (a direct
/// read is immediate, and sync disk I/O also works inside widget tests)
/// and above it the hash streams under the honest "comparing local copy…"
/// overlay. Same digest contract either way.
Future<LocalIdentity?> localFileIdentity(
  String path, {
  BuildContext? overlayContext,
}) async {
  final file = File(path);
  if (!file.existsSync()) return null;
  final size = file.statSync().size;
  if (size < _comparingOverlayMinBytes) {
    final bytes = file.readAsBytesSync();
    return LocalIdentity(
      size: size,
      sha1: crypto.sha1.convert(bytes).toString(),
    );
  }
  var overlayShown = false;
  if (overlayContext != null) {
    overlayShown = true;
    showDialog<void>(
      context: overlayContext,
      barrierDismissible: false,
      builder: (context) => const AlertDialog(
        content: Row(
          children: [
            SizedBox(
              width: 18,
              height: 18,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
            SizedBox(width: 12),
            Text('Comparing local copy…'),
          ],
        ),
      ),
    );
  }
  try {
    final digest = await crypto.sha1.bind(file.openRead()).first;
    return LocalIdentity(size: size, sha1: digest.toString());
  } finally {
    if (overlayShown && overlayContext!.mounted) {
      Navigator.of(overlayContext, rootNavigator: true).pop();
    }
  }
}

enum _CollisionChoice { overwrite, saveAsNew }

/// The single-file download confirm: destination + per-download override
/// selector (defaults to the global mode; never writes it), then the
/// enqueue-time collision flow. Returns the engine job id, or null when
/// nothing was enqueued (cancel, already-have-it, failed enqueue).
Future<BigInt?> showDownloadConfirm(
  BuildContext context, {
  required AppState state,
  required String bucketId,
  required String bucketName,
  required String remoteKey,
  required String fileId,
  required String fileName,
  required BigInt bytes,
  required String expectedSha1,
}) async {
  await state.loadDownloadDir();
  if (!context.mounted) return null;
  final controller = TextEditingController(text: state.downloadDir ?? '');
  return showDialog<BigInt>(
    context: context,
    builder: (_) => _DownloadConfirmDialog(
      state: state,
      controller: controller,
      bucketId: bucketId,
      bucketName: bucketName,
      remoteKey: remoteKey,
      fileId: fileId,
      fileName: fileName,
      bytes: bytes,
      expectedSha1: expectedSha1,
    ),
  );
}

class _DownloadConfirmDialog extends StatefulWidget {
  const _DownloadConfirmDialog({
    required this.state,
    required this.controller,
    required this.bucketId,
    required this.bucketName,
    required this.remoteKey,
    required this.fileId,
    required this.fileName,
    required this.bytes,
    required this.expectedSha1,
  });

  final AppState state;
  final TextEditingController controller;
  final String bucketId;
  final String bucketName;
  final String remoteKey;
  final String fileId;
  final String fileName;
  final BigInt bytes;
  final String expectedSha1;

  @override
  State<_DownloadConfirmDialog> createState() => _DownloadConfirmDialogState();
}

class _DownloadConfirmDialogState extends State<_DownloadConfirmDialog> {
  late config.DownloadCollisionDto _override =
      widget.state.downloadCollision ?? config.DownloadCollisionDto.ask;
  bool _working = false;

  config.DownloadCollisionDto get _effective =>
      widget.state.downloadCollision ?? _override;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dir = widget.controller.text.trim();
    final target = dir.isEmpty ? null : joinPath(dir, widget.fileName);
    final collisionMint = target != null && File(target).existsSync()
        ? nextFreeName(dir, widget.fileName)
        : null;
    return AlertDialog(
      // Destination preview + mint line make this dialog tall — it scrolls
      // instead of depending on window height (dialog honesty law).
      scrollable: true,
      title: Text('Download “${widget.fileName}”'),
      content: SizedBox(
        width: 480,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            Text(
              'from “${widget.remoteKey}” in ${widget.bucketName}',
              style: theme.textTheme.bodySmall,
            ),
            Text(
              '${widget.bytes.prettyBytes()} — the engine verifies every '
              'byte against B2’s content hash (sha1) before the file '
              'lands.',
              style: theme.textTheme.bodySmall,
            ),
            TextField(
              controller: widget.controller,
              enabled: !_working,
              decoration: InputDecoration(
                labelText: 'Destination folder',
                hintText: '/home/you/Downloads',
                suffixIcon: IconButton(
                  tooltip: 'Choose folder…',
                  icon: const Icon(Icons.folder_open),
                  onPressed: _working ? null : () => _pickFolder(),
                ),
              ),
              onChanged: (_) => setState(() {}),
            ),
            if (target != null)
              Text(
                'Lands as $target'
                '${collisionMint == null ? '' : ' — a same-name file is '
                    'already there, so save-as-new would land as '
                    '${joinPath(dir, collisionMint)}'}',
                style: theme.textTheme.bodySmall,
              ),
            const Text('If a file with the same name is already there:'),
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
              selected: {_override},
              onSelectionChanged: _working
                  ? null
                  : (selection) =>
                      setState(() => _override = selection.first),
            ),
            Text(
              downloadCollisionSentence(_effective),
              style: theme.textTheme.bodySmall,
            ),
            Text(
              'Overrides this download only — your saved default (the '
              'Downloads card) stays how it is.',
              style: theme.textTheme.bodySmall,
            ),
            if (widget.state.engineError != null)
              Text(
                widget.state.engineError!,
                style: theme.textTheme.bodySmall
                    ?.copyWith(color: theme.colorScheme.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _working ? null : () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: dir.isEmpty || _working ? null : () => _confirm(dir),
          child: const Text('Download'),
        ),
      ],
    );
  }

  Future<void> _pickFolder() async {
    final dir = await fs.getDirectoryPath();
    if (dir == null) return;
    if (!mounted) return;
    widget.controller.text = dir;
    setState(() {});
  }

  /// The enqueue-time gate (laws live at the top of this file):
  /// - saveAsNew on an existing file → mint directly, no question,
  ///   no hashing (the name is the decision).
  /// - otherwise an existing file → hash it (honest comparing overlay)
  ///   and resolve skip-identical / ask.
  /// - no file → straight to the enqueue.
  Future<void> _confirm(String dir) async {
    setState(() => _working = true);
    final targetPath = joinPath(dir, widget.fileName);
    var chosenName = widget.fileName;
    var chosenPath = targetPath;
    var dialogClosed = false;
    var exists = File(targetPath).existsSync();
    try {
      if (exists && _effective == config.DownloadCollisionDto.saveAsNew) {
        chosenName = nextFreeName(dir, widget.fileName);
        chosenPath = joinPath(dir, chosenName);
        exists = false;
      }
      if (exists) {
        final identity = await localFileIdentity(
          targetPath,
          overlayContext: context,
        );
        if (identity != null) {
          final choice = await _resolveCollision(
            identity,
            targetPath,
            dir,
          );
          if (choice == null) {
            // Cancel at the gate: zero engine jobs, zero writes.
            dialogClosed = true;
            if (mounted) Navigator.pop(context);
            return;
          }
          if (choice == _CollisionChoice.saveAsNew) {
            chosenName = nextFreeName(dir, widget.fileName);
            chosenPath = joinPath(dir, chosenName);
          }
        } else {
          // Deleted under us between existsSync and the hash — plain path.
          exists = false;
        }
      }
      final id = await widget.state.enqueueDownload(
        bucketId: widget.bucketId,
        fileId: widget.fileId,
        fileName: chosenName,
        expectedSha1: widget.expectedSha1,
        destination: chosenPath,
      );
      if (id != null) {
        await widget.state.setDownloadDir(dir);
        dialogClosed = true;
        if (mounted) Navigator.pop(context, id);
      } else {
        // Failed enqueue: stay open, the loud error renders inline.
        setState(() => _working = false);
      }
    } finally {
      if (!dialogClosed && mounted) setState(() => _working = false);
    }
  }

  /// One decision point for every collision flavor. The dialog names the
  /// exact file being replaced and (when identity came from a compare)
  /// what the content hash said.
  Future<_CollisionChoice?> _resolveCollision(
    LocalIdentity identity,
    String targetPath,
    String dir,
  ) async {
    final byteIdentical =
        identity.size == widget.bytes.toInt() &&
        identity.sha1 == widget.expectedSha1;
    if (_effective == config.DownloadCollisionDto.skipIdentical &&
        byteIdentical) {
      await _showAlreadyHaveIt(identity);
      return null; // never enqueues, never writes
    }
    final different = _effective == config.DownloadCollisionDto.skipIdentical;
    final minted = nextFreeName(dir, widget.fileName);
    return showDialog<_CollisionChoice>(
      context: context,
      builder: (choiceContext) => AlertDialog(
        title: Text(
          different
              ? '“${widget.fileName}” exists with different content'
              : '“${widget.fileName}” already exists here',
        ),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            Text(
              targetPath,
              style: const TextStyle(fontFamily: 'monospace'),
            ),
            Text(
              '${BigInt.from(identity.size).prettyBytes()}'
              '${different ? ' — the content hash differs (local sha1 '
                  '${identity.sha1.substring(0, 8)}…, incoming sha1 '
                  '${widget.expectedSha1.substring(0, 8)}…)' : ''}',
              style: Theme.of(choiceContext).textTheme.bodySmall,
            ),
            const Text(
              'Overwrite replaces that exact file. Save as new writes the '
              'next free name instead. Cancel changes nothing.',
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(choiceContext),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () =>
                Navigator.pop(choiceContext, _CollisionChoice.overwrite),
            child: const Text('Overwrite it'),
          ),
          FilledButton(
            onPressed: () =>
                Navigator.pop(choiceContext, _CollisionChoice.saveAsNew),
            child: Text('Save as “$minted”'),
          ),
        ],
      ),
    );
  }

  Future<void> _showAlreadyHaveIt(LocalIdentity identity) {
    return showDialog<void>(
      context: context,
      builder: (infoContext) => AlertDialog(
        title: const Text('You already have this file'),
        content: Text(
          '“${widget.fileName}” is already here, byte-identical: same size '
          '(${BigInt.from(identity.size).prettyBytes()}) and the same '
          'content hash (sha1 ${identity.sha1.substring(0, 8)}…). Nothing '
          'was downloaded.',
        ),
        actions: [
          FilledButton(
            onPressed: () => Navigator.pop(infoContext),
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}

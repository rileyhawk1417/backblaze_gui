import 'package:flutter/material.dart';

import '../state/app_state.dart';
import '../util/format.dart';

/// Storage browser: buckets list on the left, file names page on the right.
/// Slice-1 shows names + sizes; per-bucket drill-down UX grows with features.
class StoragePage extends StatelessWidget {
  const StoragePage({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    if (!state.isConnected) {
      return const _NotConnected();
    }
    return Padding(
      padding: const EdgeInsets.all(16),
      child: LayoutBuilder(builder: (context, constraints) {
        final wide = constraints.maxWidth > 880;
        final buckets = _BucketPane(state: state);
        final files = _FilesPane(state: state);
        if (wide) {
          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(width: 300, child: buckets),
              const VerticalDivider(),
              Expanded(child: files),
            ],
          );
        }
        return Column(children: [buckets, const Divider(), Expanded(child: files)]);
      }),
    );
  }
}

class _NotConnected extends StatelessWidget {
  const _NotConnected();

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.cloud_off_outlined, size: 48),
          const SizedBox(height: 12),
          const Text('Not connected — authorize on the Connection page first.'),
          const SizedBox(height: 12),
          FilledButton(
            onPressed: () => Navigator.of(context).popUntil((r) => r.isFirst),
            child: const Text('Go to Connection'),
          ),
        ],
      ),
    );
  }
}

class _BucketPane extends StatelessWidget {
  const _BucketPane({required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Text('Buckets', style: Theme.of(context).textTheme.titleMedium),
            const Spacer(),
            IconButton(
              tooltip: 'Refresh',
              onPressed: state.isConnected ? state.refreshBuckets : null,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        if (state.buckets.isEmpty)
          const Padding(padding: EdgeInsets.symmetric(vertical: 12), child: Text('(none visible)')),
        for (final bucket in state.buckets)
          ListTile(
            selected: bucket == state.selectedBucket,
            title: Text(bucket.bucketName),
            subtitle: Text('${bucket.bucketType} · ${bucket.bucketId}'),
            onTap: () => state.selectBucket(bucket),
          ),
      ],
    );
  }
}

class _FilesPane extends StatelessWidget {
  const _FilesPane({required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    final bucket = state.selectedBucket;
    if (bucket == null) return const Center(child: Text('Pick a bucket to browse.'));
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Files in ${bucket.bucketName}', style: theme.textTheme.titleMedium),
                  Text(
                    '${state.files.length} shown'
                    "${state.nextFileName != null ? " · more available" : ""}",
                    style: theme.textTheme.bodySmall,
                  ),
                ],
              ),
            ),
          ],
        ),
        if (state.filesError != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Text(state.filesError!, style: TextStyle(color: theme.colorScheme.error)),
          ),
        const Divider(),
        Expanded(
          child: state.files.isEmpty
              ? const Center(child: Text('(no file names on this page)'))
              : ListView(
                  children: [
                    for (final f in state.files)
                      ListTile(
                        dense: true,
                        title: Text(f.fileName, overflow: TextOverflow.ellipsis),
                        subtitle: Text(
                          '${f.contentType} · ${f.uploadTimestampMs.prettyTimestampMs()}',
                          overflow: TextOverflow.ellipsis,
                        ),
                        trailing: Text(f.contentLength.prettyBytes()),
                      ),
                  ],
                ),
        ),
        if (state.nextFileName != null)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: OutlinedButton.icon(
              icon: state.loadingFiles
                  ? const SizedBox(
                      width: 14, height: 14,
                      child: CircularProgressIndicator(strokeWidth: 2))
                  : const Icon(Icons.unfold_more),
              label: const Text('Load next page'),
              onPressed: state.loadingFiles ? null : state.loadMoreFiles,
            ),
          ),
      ],
    );
  }
}
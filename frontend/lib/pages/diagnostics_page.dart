import 'package:flutter/material.dart';

import '../boundary_lab.dart';

/// The T002 boundary lab stays reachable as a diagnostics tool: the probe
/// page runs the six crossings on demand. When engine slices land, this page
/// grows the engine-event health checks alongside.
class DiagnosticsPage extends StatelessWidget {
  const DiagnosticsPage({super.key});

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.science_outlined, size: 48),
          const SizedBox(height: 12),
          const Text('Rust↔Dart boundary diagnostics'),
          const SizedBox(height: 4),
          const Text(
            'Runs the T002 crossings: DTO echo, paging, stream, typed error, '
            'panic-at-boundary, opaque lifecycle.',
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 16),
          FilledButton.icon(
            icon: const Icon(Icons.play_arrow),
            label: const Text('Run boundary lab'),
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(builder: (_) => const BoundaryLabPage()),
            ),
          ),
        ],
      ),
    );
  }
}

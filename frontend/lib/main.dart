import 'dart:io';

import 'package:flutter/material.dart';

import 'boundary_lab.dart';
import 'src/rust/frb_generated.dart';

// T002: RUN_BOUNDARY_LAB=true turns the app into a self-driving probe
// harness (no UI, prints [LAB] lines, exits 0/1). Normal runs keep the
// placeholder shell. The real shell is T012's job.
const _labAutoRun = bool.fromEnvironment('RUN_BOUNDARY_LAB', defaultValue: false);

Future<void> main() async {
  await RustLib.init();
  if (_labAutoRun) {
    final code = await runBoundaryLabAuto();
    exit(code);
  }
  runApp(const BackblazeGuiApp());
}

class BackblazeGuiApp extends StatelessWidget {
  const BackblazeGuiApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'backblaze_gui',
      theme: ThemeData(
        useMaterial3: true,
        colorScheme: ColorScheme.fromSeed(seedColor: Colors.brown),
      ),
      home: const HomeShell(),
    );
  }
}

class HomeShell extends StatelessWidget {
  const HomeShell({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('backblaze_gui shell — T002')),
      body: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Text('Placeholder shell — the real shell is T012.'),
            const SizedBox(height: 16),
            FilledButton.icon(
              icon: const Icon(Icons.science),
              label: const Text('Open Boundary Lab'),
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(builder: (_) => const BoundaryLabPage()),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

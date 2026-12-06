import 'dart:io';

import 'package:backblaze_gui/pages/transfers_page.dart';
import 'package:file_selector/file_selector.dart' as fs;
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('remoteNameFromPick', () {
    test('returns the file name from a pick (XFile.name contract)', () {
      final picked = fs.XFile('/home/riley/footage/cut final.mp4');
      expect(remoteNameFromPick(picked), 'cut final.mp4');
    });

    test('splits on the platform separator — linux is /', () {
      if (Platform.pathSeparator != '/') return;
      final picked = fs.XFile('/tmp/deep/nest/asset.png');
      expect(remoteNameFromPick(picked), 'asset.png');
    });

    test('plain filename has no directory part', () {
      final picked = fs.XFile('notes.txt');
      expect(remoteNameFromPick(picked), 'notes.txt');
    });
  });

  group('applyDroppedPathToEnqueueForm (T015 drop seam)', () {
    late Directory dir;
    late File file;
    setUp(() {
      dir = Directory.systemTemp.createTempSync('b2gui-drop-');
      file = File('${dir.path}/clip.mov');
      file.writeAsStringSync('x');
    });
    tearDown(() => dir.deleteSync(recursive: true));

    test('a dropped FILE rides the source-pick seam with the name prefilled', () {
      String? source;
      String? destination;
      applyDroppedPathToEnqueueForm(
        path: file.path,
        onSource: (p) => source = p,
        onDestination: (d) => destination = d,
      );
      expect(source, file.path);
      expect(destination, isNull);
    });

    test('a dropped DIRECTORY rides the destination-pick seam', () {
      String? source;
      String? destination;
      applyDroppedPathToEnqueueForm(
        path: dir.path,
        onSource: (p) => source = p,
        onDestination: (d) => destination = d,
      );
      expect(destination, dir.path);
      expect(source, isNull);
    });
  });

  group('sourcePathFromPick', () {
    test('passes the picked path through verbatim', () {
      final picked = fs.XFile('/data/raw/blob.bin');
      expect(sourcePathFromPick(picked), '/data/raw/blob.bin');
    });
  });

  group('destinationFor', () {
    test('null directory → null destination (memory only)', () {
      expect(destinationFor(null, 'file.bin'), isNull);
    });

    test('empty directory → null destination', () {
      expect(destinationFor('', 'file.bin'), isNull);
    });

    test('joins directory + remote base name with the platform separator', () {
      if (Platform.pathSeparator != '/') return;
      expect(
        destinationFor('/home/riley/drop', 'a/b/file.bin'),
        '/home/riley/drop/file.bin',
      );
    });

    test('remote name with / parents uses only the final segment', () {
      if (Platform.pathSeparator != '/') return;
      expect(
        destinationFor('/srv/dl', 'archive/2026/recording-01.mkv'),
        '/srv/dl/recording-01.mkv',
      );
    });

    test('directory already ending in the separator does not double it', () {
      if (Platform.pathSeparator != '/') return;
      expect(destinationFor('/mnt/share/', 'x.txt'), '/mnt/share/x.txt');
      expect(destinationFor('/mnt/share', 'x.txt'), '/mnt/share/x.txt');
    });
  });
}

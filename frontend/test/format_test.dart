import 'package:backblaze_gui/util/format.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('prettyBytes speaks BigInt and never truncates', () {
    expect(BigInt.from(0).prettyBytes(), '0 B');
    expect(BigInt.from(512).prettyBytes(), '512 B');
    expect(BigInt.from(1023).prettyBytes(), '1023 B');
    expect(BigInt.from(1024).prettyBytes(), '1 KiB');
    expect(BigInt.from(1536).prettyBytes(), '1.5 KiB');
    expect(BigInt.from(1024 * 1024).prettyBytes(), '1 MiB');
    expect(BigInt.from(105000000).prettyBytes(), '100 MiB');
    expect(BigInt.from(1073741824).prettyBytes(), '1 GiB');
    expect(BigInt.from(1 << 40).prettyBytes(), '1 TiB');
    // >=100 values drop decimals; past the last step stays in TiB instead of inventing units
    expect((BigInt.from(1024) * (BigInt.one << 40)).prettyBytes(), '1024 TiB');
  });

  test('prettyTimestampMs renders fixed-width', () {
    final ts = BigInt.from(1_795_962_847_505); // fixture-style timestamp
    expect(ts.prettyTimestampMs(), hasLength(16));
    expect(ts.prettyTimestampMs().substring(0, 4), hasLength(4));
  });
}

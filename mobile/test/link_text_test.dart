import 'package:flutter_test/flutter_test.dart';
import 'package:prime_mobile/widgets/link_text.dart';

void main() {
  List<String?> urls(String t) => splitLinks(t).map((p) => p.$2).whereType<String>().toList();

  test('finds links and leaves punctuation outside', () {
    expect(urls('See https://pelaautomation.app/pp2/api/health.'), ['https://pelaautomation.app/pp2/api/health']);
    expect(urls('(docs: https://example.com/a_(b)) ok'), ['https://example.com/a_(b)']);
    expect(urls('www.prime.lk, and http://x.lk/q?a=1&b=2!'), ['https://www.prime.lk', 'http://x.lk/q?a=1&b=2']);
    expect(urls('no link here'), isEmpty);
    expect(splitLinks('a https://x.lk b').map((p) => p.$1).join(), 'a https://x.lk b');
  });
}

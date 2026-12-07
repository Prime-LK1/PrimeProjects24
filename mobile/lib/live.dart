// Real-time connection (WebSocket) while the app is open. When the app goes to
// the background it disconnects, and the server sends push notifications instead.
import 'dart:async';
import 'dart:convert';

import 'package:web_socket_channel/web_socket_channel.dart';

import 'api.dart';

class Live {
  Live._();
  static final Live instance = Live._();

  final _events = StreamController<Map<String, dynamic>>.broadcast();
  Stream<Map<String, dynamic>> get events => _events.stream;
  final online = StreamController<bool>.broadcast();

  WebSocketChannel? _ch;
  StreamSubscription? _sub;
  Timer? _retry, _ping;
  int _attempt = 0;
  bool _running = false;

  void start() {
    if (_running) return;
    _running = true;
    _connect();
    _ping ??= Timer.periodic(const Duration(seconds: 25), (_) => send({'type': 'ping'}));
  }

  void stop() {
    _running = false;
    _retry?.cancel();
    _sub?.cancel();
    _ch?.sink.close();
    _ch = null;
  }

  void send(Map<String, dynamic> m) {
    try {
      _ch?.sink.add(jsonEncode(m));
    } catch (_) {}
  }

  Future<void> _connect() async {
    if (!_running) return;
    String? token;
    try {
      token = await api.freshToken();
    } catch (_) {}
    if (token == null) return _schedule();
    final url = '${api.server.replaceFirst(RegExp(r'^http'), 'ws')}/api/ws?client=mobile&token=${Uri.encodeQueryComponent(token)}';
    try {
      final ch = WebSocketChannel.connect(Uri.parse(url));
      await ch.ready;
      _ch = ch;
      _attempt = 0;
      online.add(true);
      _sub = ch.stream.listen(
        (data) {
          try {
            _events.add(Map<String, dynamic>.from(jsonDecode(data as String)));
          } catch (_) {}
        },
        onDone: () {
          online.add(false);
          _schedule();
        },
        onError: (_) {},
        cancelOnError: false,
      );
    } catch (_) {
      online.add(false);
      _schedule();
    }
  }

  void _schedule() {
    if (!_running) return;
    _retry?.cancel();
    final secs = [1, 2, 4, 8, 15, 30][_attempt.clamp(0, 5)];
    _attempt++;
    _retry = Timer(Duration(seconds: secs), _connect);
  }
}

final live = Live.instance;

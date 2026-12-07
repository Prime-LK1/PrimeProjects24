// Notifications on the phone:
//  • while the app is open: local notifications for events from the live connection;
//  • in the background / closed: Firebase push sent by the server (needs
//    android/app/google-services.json — see mobile/README.md). Without it the app
//    still works, just without background notifications.
import 'dart:io';

import 'package:firebase_core/firebase_core.dart';
import 'package:firebase_messaging/firebase_messaging.dart';

import 'dart:ui' show Color;

import 'package:flutter/foundation.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

import 'api.dart';

typedef OpenTarget = void Function(Map<String, dynamic> data);

class Push {
  static final _local = FlutterLocalNotificationsPlugin();
  static bool _localReady = false;
  static bool firebaseReady = false;
  static String? _token;
  static OpenTarget? onOpen;
  static int _id = 0;

  static bool get _mobile => !kIsWeb && (Platform.isAndroid || Platform.isIOS);

  static Future<void> init() async {
    // Phones only (the Linux build of this app is just for automated UI tests).
    if (!_mobile) return;
    try {
      await _local.initialize(
        settings: const InitializationSettings(
          android: AndroidInitializationSettings('@mipmap/ic_launcher'),
          iOS: DarwinInitializationSettings(),
          linux: LinuxInitializationSettings(defaultActionName: 'Open'),
        ),
        onDidReceiveNotificationResponse: (r) => _open(r.payload),
      );
      final android = _local.resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>();
      await android?.createNotificationChannel(
        const AndroidNotificationChannel(
          'prime_default',
          'Messages and tasks',
          description: 'New messages, assigned tasks and status changes',
          importance: Importance.high,
        ),
      );
      await android?.requestNotificationsPermission();
      _localReady = true;
    } catch (e) {
      debugPrint('local notifications unavailable: $e');
    }
  }

  static void _open(String? payload) {
    if (payload == null || payload.isEmpty) return;
    final parts = payload.split('|');
    if (parts.length == 2) onOpen?.call({parts[0]: parts[1]});
  }

  /// Shows a notification while the app is open (payload "task_id|…" or "conversation_id|…").
  static Future<void> show(String title, String body, {String? payload}) async {
    if (!_localReady) return;
    try {
      await _local.show(
        id: _id++ & 0x7fffffff,
        title: title,
        body: body.length > 240 ? '${body.substring(0, 240)}…' : body,
        notificationDetails: const NotificationDetails(
          android: AndroidNotificationDetails(
            'prime_default',
            'Messages and tasks',
            importance: Importance.high,
            priority: Priority.high,
            color: Color(0xFF8A2A2B),
          ),
          iOS: DarwinNotificationDetails(),
          linux: LinuxNotificationDetails(),
        ),
        payload: payload,
      );
    } catch (_) {}
  }

  /// After sign-in: register this phone for Firebase push with the server.
  static Future<void> registerDevice() async {
    if (!_mobile) return;
    try {
      if (Firebase.apps.isEmpty) await Firebase.initializeApp();
      firebaseReady = true;
      final fm = FirebaseMessaging.instance;
      await fm.requestPermission();
      // getToken()/onTokenRefresh give the classic FCM registration token, which the
      // server's HTTP v1 send uses. (Their replacement, register()/onRegistered, is newer.)
      // ignore: deprecated_member_use
      _token = await fm.getToken();
      if (_token != null) await _send(_token!);
      // ignore: deprecated_member_use
      fm.onTokenRefresh.listen((t) {
        _token = t;
        _send(t);
      });
      FirebaseMessaging.onMessageOpenedApp.listen((m) => onOpen?.call(m.data));
      final initial = await fm.getInitialMessage();
      if (initial != null) onOpen?.call(initial.data);
    } catch (e) {
      // No google-services.json in this build → background push is off.
      debugPrint('Firebase push not configured: $e');
    }
  }

  static Future<void> _send(String token) async {
    try {
      await api.post('/devices', {'platform': Platform.isIOS ? 'ios' : 'android', 'token': token});
    } catch (_) {}
  }

  /// On sign-out: stop this phone receiving the user's notifications.
  static Future<void> unregisterDevice() async {
    if (_token == null) return;
    try {
      await api.req('DELETE', '/devices', body: {'platform': Platform.isIOS ? 'ios' : 'android', 'token': _token});
    } catch (_) {}
  }
}

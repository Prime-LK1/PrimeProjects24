// Drives the real app (phone-sized window) against a running server with demo data.
// Run through tests/mobile_ui_test.py, which starts the server and seeds the data.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:dio/dio.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:prime_mobile/app_state.dart';
import 'package:prime_mobile/main.dart';
import 'package:provider/provider.dart';

const server = String.fromEnvironment('SERVER');
const shots = String.fromEnvironment('SHOTS', defaultValue: '/tmp/pp24-mobile-shots');
const kasToken = String.fromEnvironment('KAS_TOKEN');
const dmId = String.fromEnvironment('DM_ID');

final rootKey = GlobalKey();
final dio = Dio(BaseOptions(baseUrl: '$server/api', validateStatus: (_) => true));

Future<void> launch(WidgetTester tester) async {
  final state = AppState();
  await tester.pumpWidget(
    RepaintBoundary(
      key: rootKey,
      child: ChangeNotifierProvider.value(value: state, child: const PrimeApp()),
    ),
  );
  await state.boot();
  await tester.pump();
}

Future<void> back(WidgetTester tester) async {
  await settle(tester, 800);
  await tester.tap(find.byType(BackButton).hitTestable().last);
  await settle(tester, 800);
}

Future<void> waitFor(WidgetTester tester, Finder f, {int seconds = 15}) async {
  for (var i = 0; i < seconds * 10; i++) {
    await tester.pump(const Duration(milliseconds: 100));
    if (f.evaluate().isNotEmpty) return;
  }
  await shot('FAILED');
  throw TestFailure('Timed out waiting for $f');
}

Future<void> settle(WidgetTester tester, [int ms = 600]) async {
  for (var i = 0; i < ms ~/ 50; i++) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

Future<void> shot(String name) async {
  final b = rootKey.currentContext!.findRenderObject() as RenderRepaintBoundary;
  final img = await b.toImage(pixelRatio: 2);
  final png = await img.toByteData(format: ui.ImageByteFormat.png);
  await Directory(shots).create(recursive: true);
  await File('$shots/$name.png').writeAsBytes(png!.buffer.asUint8List());
}

/// Types into the TextField with this label (falls back to setting the controller).
Future<void> type(WidgetTester tester, String label, String text) async {
  final f = find.widgetWithText(TextField, label).first;
  await waitFor(tester, f);
  await tester.enterText(f, text);
  await tester.pump();
  final c = tester.widget<TextField>(f).controller;
  if (c != null && c.text != text) c.text = text;
  await tester.pump();
}

Future<void> tapText(WidgetTester tester, String text) async {
  final f = find.text(text).hitTestable();
  await waitFor(tester, f);
  await tester.tap(f.first);
  await settle(tester);
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('mobile app end to end', (tester) async {
    tester.view.physicalSize = const Size(412 * 2, 892 * 2);
    tester.view.devicePixelRatio = 2;

    // ---------- sign in ----------
    await launch(tester);
    await waitFor(tester, find.text('Sign in to PrimeProjects24'));
    expect(find.text('Server settings'), findsNothing); // address is built in (SERVER_URL)
    await waitFor(tester, find.text('Create an account'));
    await type(tester, 'Email', 'mala@prime.lk');
    await type(tester, 'Password', 'wrong');
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await waitFor(tester, find.text('Incorrect email or password'));
    await shot('m01-login');
    await type(tester, 'Password', 'MgrPass2026');
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await waitFor(tester, find.text('Prepare Q1 site budget'));
    await settle(tester, 1000);
    await shot('m02-tasks');
    debugPrint('ok  sign in, task list');

    // ---------- task detail + chat ----------
    await tapText(tester, 'Prepare Q1 site budget');
    await waitFor(tester, find.text('supplier-quotes.pdf'));
    await shot('m03-task-detail');
    await tapText(tester, 'Chat');
    await waitFor(tester, find.textContaining('last year'));
    await settle(tester, 800);
    await shot('m04-task-chat');
    await back(tester);
    await settle(tester);
    debugPrint('ok  task detail, files, task chat');

    // ---------- overdue → reason required ----------
    await tapText(tester, 'Safety inspection — Block B');
    await waitFor(tester, find.text('Overdue'));
    await tapText(tester, 'Mark completed');
    await waitFor(tester, find.text('Overdue task — reason required'));
    await tester.tap(find.text('Complete task'));
    await waitFor(tester, find.textContaining('at least 5 characters'));
    await type(tester, 'Reason for the delay', 'Inspector only available today');
    await tester.tap(find.text('Complete task'));
    await waitFor(tester, find.text('Inspector only available today'));
    expect(find.text('Completed'), findsWidgets);
    await shot('m05-overdue-completed');
    await back(tester);
    await settle(tester);
    debugPrint('ok  overdue task completed with reason');

    // ---------- new task ----------
    await tapText(tester, 'New task');
    await type(tester, 'Title', 'Order safety helmets');
    await tester.tap(find.text('Choose').first);
    await settle(tester);
    await tapText(tester, 'Nimal Fernando');
    await tester.tap(find.textContaining('Done (1)'));
    await settle(tester);
    await shot('m06-new-task');
    await tester.tap(find.widgetWithText(FilledButton, 'Create task'));
    await waitFor(tester, find.text('Order safety helmets'));
    await settle(tester, 1200);
    await back(tester);
    await settle(tester);
    debugPrint('ok  create task with assignee');

    // ---------- chats: live message, reply, seen ticks, message info ----------
    await tester.tap(find.text('Chats'));
    await waitFor(tester, find.text('Kasun Silva'));
    await dio.post(
      '/conversations/$dmId/messages',
      data: {'body': 'Sent you the draft just now.'},
      options: Options(headers: {'Authorization': 'Bearer $kasToken'}),
    );
    await waitFor(tester, find.text('Sent you the draft just now.'));
    await shot('m07-chats');
    await tapText(tester, 'Kasun Silva');
    await waitFor(tester, find.textContaining('Sent you the draft'));
    await type(tester, 'Write a message…', 'Thanks Kasun, reviewing now.');
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, find.text('Thanks Kasun, reviewing now.'));
    expect(find.text(' ✓'), findsWidgets);
    await dio.post(
      '/conversations/$dmId/read',
      data: {},
      options: Options(headers: {'Authorization': 'Bearer $kasToken'}),
    );
    await waitFor(tester, find.text('Seen'));
    expect(find.text(' ✓✓'), findsWidgets);
    await shot('m08-chat-seen');
    await tester.longPress(find.text('Thanks Kasun, reviewing now.'));
    await settle(tester);
    await tapText(tester, 'Message info (seen by)');
    await waitFor(tester, find.text('SEEN BY (1)'));
    await settle(tester, 800);
    await shot('m09-message-info');
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);
    await back(tester);
    await settle(tester);
    debugPrint('ok  live chat, reply, seen ticks, message info');

    // ---------- users, alerts, dark theme ----------
    await tester.tap(find.text('Users'));
    await waitFor(tester, find.text('Kasun Silva'));
    await shot('m10-users');
    await tester.tap(find.text('Alerts'));
    await waitFor(tester, find.text('Notifications'));
    await tester.tap(find.text('Settings'));
    await waitFor(tester, find.text('APPEARANCE'));
    await tester.tap(find.text('Dark'));
    await settle(tester, 800);
    await shot('m11-settings-dark');
    await tester.tap(find.text('Tasks'));
    await settle(tester, 800);
    await shot('m12-tasks-dark');
    debugPrint('ok  users, alerts, settings, dark theme');

    // ---------- reports ----------
    await tester.tap(find.byTooltip('Reports'));
    await waitFor(tester, find.textContaining('Reason: Inspector only available today'));
    await settle(tester, 800);
    await shot('m12b-reports-dark');
    expect(find.text('Completed late'), findsWidgets);
    await back(tester);
    debugPrint('ok  reports');

    // ---------- reopen the app: still signed in ----------
    await tester.pumpWidget(const SizedBox());
    await settle(tester);
    await launch(tester);
    await waitFor(tester, find.text('Prepare Q1 site budget'));
    expect(find.text('Sign in to PrimeProjects24'), findsNothing);
    debugPrint('ok  reopening the app keeps you signed in');

    // ---------- administrator: approve a sign-up, grant permission ----------
    await tester.tap(find.text('Settings'));
    await waitFor(tester, find.text('APPEARANCE'));
    await tester.scrollUntilVisible(find.text('Sign out'), 300, scrollable: find.byType(Scrollable).first);
    await tester.tap(find.text('Sign out'));
    await settle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await waitFor(tester, find.text('Sign in to PrimeProjects24'));
    await type(tester, 'Email', 'boss@prime.lk');
    await type(tester, 'Password', 'BossPass2026');
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await waitFor(tester, find.text('Tasks'));
    await tester.tap(find.text('Users'));
    await waitFor(tester, find.text('Waiting for approval (1)'));
    await shot('m13-approval');
    await tester.tap(find.text('Approve'));
    await waitFor(tester, find.textContaining('approved'));
    await settle(tester, 800);
    await tapText(tester, 'Ruwan Signup');
    await waitFor(tester, find.text('Can create tasks'));
    await tester.tap(find.widgetWithText(SwitchListTile, 'Can create tasks'));
    await waitFor(tester, find.textContaining('can now create tasks'));
    await shot('m14-permissions');
    debugPrint('ok  admin approves sign-up and grants create-tasks');
  });
}

// Drives the real app (phone-sized window) against a running server with demo data.
// Run through tests/mobile_ui_test.py, which starts the server and seeds the data.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:dio/dio.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:prime_mobile/api.dart';
import 'package:prime_mobile/app_state.dart';
import 'package:prime_mobile/util.dart' show PersonChip;
import 'package:prime_mobile/widgets/file_widgets.dart' show LocalFile, chooseFilesForTest;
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
    // assignee chips open the profile sheet
    await tester.ensureVisible(find.widgetWithText(PersonChip, 'Nimal Fernando'));
    await tester.tap(find.widgetWithText(PersonChip, 'Nimal Fernando'));
    await waitFor(tester, find.text('nimal@prime.lk'));
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);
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
    await waitFor(tester, find.text('Completed'));
    await waitFor(tester, find.text('Inspector only available today'));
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
    // Kasun follows as a viewer
    await tester.tap(find.text('Choose').last);
    await settle(tester);
    await tapText(tester, 'Kasun Silva');
    await tester.tap(find.textContaining('Done (1)'));
    await settle(tester);
    // checklist: "Add item" twice; a pasted list becomes items
    final form = find.byType(Scrollable).hitTestable().first;
    await tester.scrollUntilVisible(find.text('Attach files'), 120, scrollable: form);
    await settle(tester);
    await tester.tap(find.text('Add item'));
    await settle(tester);
    Finder line(int i) => find.widgetWithText(TextField, 'Checklist item').at(i);
    await tester.enterText(line(0), 'Count the team');
    await tester.testTextInput.receiveAction(TextInputAction.next); // Enter adds the next line
    await settle(tester);
    expect(find.widgetWithText(TextField, 'Checklist item'), findsNWidgets(2));
    await tester.enterText(line(1), '- Get two quotes\n- Place the order');
    await settle(tester);
    expect(find.widgetWithText(TextField, 'Checklist item'), findsNWidgets(3));
    // a file
    chooseFilesForTest = () async => [
      LocalFile('helmet-spec.txt', 5, () => Stream.value([104, 101, 108, 108, 111])),
    ];
    await tester.ensureVisible(find.text('Attach files'));
    await settle(tester);
    await tester.tap(find.text('Attach files'));
    await waitFor(tester, find.textContaining('✓ Uploaded', findRichText: true));
    await settle(tester);
    await shot('m06-new-task');
    await tester.scrollUntilVisible(find.widgetWithText(FilledButton, 'Create task'), 120, scrollable: form);
    await settle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Create task'));
    await waitFor(tester, find.text('CHECKLIST (0/3)'));
    await settle(tester, 1200);
    debugPrint('ok  create task with assignee, viewer, checklist and file');

    // tick one; the viewer (Kasun) ticks another → appears live; untick mine
    await tester.ensureVisible(find.byKey(const Key('check-Place the order')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('check-Count the team')));
    await waitFor(tester, find.text('CHECKLIST (1/3)'));
    await waitFor(tester, find.textContaining('Mala Perera · '));
    final kas = Options(headers: {'Authorization': 'Bearer $kasToken'});
    final list = (await dio.get('/tasks', options: kas)).data as List;
    final task = (await dio.get('/tasks/${list.firstWhere((t) => t['title'] == 'Order safety helmets')['id']}', options: kas)).data;
    expect([for (final i in task['checklist']) i['done']], [true, false, false]);
    expect(task['attachments'][0]['file_name'], 'helmet-spec.txt');
    await dio.post('/tasks/${task['id']}/checklist/${task['checklist'][1]['id']}', data: {'done': true}, options: kas);
    await waitFor(tester, find.text('CHECKLIST (2/3)'));
    await waitFor(tester, find.textContaining('Kasun Silva · '));
    await settle(tester);
    await shot('m06b-checklist');
    await tester.tap(find.byKey(const Key('check-Count the team')));
    await waitFor(tester, find.text('CHECKLIST (1/3)'));
    await settle(tester, 1000);
    expect(find.text('CHECKLIST (1/3)'), findsOneWidget);
    await tester.scrollUntilVisible(find.text('helmet-spec.txt'), 120, scrollable: find.byType(Scrollable).hitTestable().first);
    await back(tester);
    await waitFor(tester, find.text('1/3'));
    await shot('m06c-list-count');
    debugPrint('ok  checklist: tick, live tick from a viewer, untick, count in the list');

    // ---------- a newer app build is published → update banner, "Later" hides it ----------
    expect(find.textContaining('is available'), findsNothing);
    await Dio().post(
      '$server/api/app-version',
      data: {'build': 6, 'version': '1.0.6', 'download_url': 'https://github.com/Prime-LK1/PrimeProjects24#downloads'},
      options: Options(headers: {'Authorization': 'Bearer mobile-release-token'}),
    );
    await waitFor(tester, find.text('Version 1.0.6 is available'));
    await shot('m06b-update-banner');
    await tapText(tester, 'Later');
    expect(find.text('Version 1.0.6 is available'), findsNothing);
    debugPrint('ok  update banner for a newer build');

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
    // online status in the header: Kasun opens an app → "Active now"; closes it → "Last seen just now"
    final kasWs = await WebSocket.connect('${server.replaceFirst('http', 'ws')}/api/ws?token=$kasToken');
    await waitFor(tester, find.text('Active now'));
    expect(find.byKey(const Key('online-dot')), findsOneWidget);
    await shot('m07b-active-now');
    await kasWs.close();
    await waitFor(tester, find.text('Last seen just now'));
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

    // reactions: tap a message → emoji bar; react; others' reaction live; who reacted; remove mine
    await tester.tap(find.text('Sent you the draft just now.'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('react-Like')));
    await waitFor(tester, find.byKey(const Key('chip-Like')));
    final msgs =
        (await dio.get('/conversations/$dmId/messages', options: Options(headers: {'Authorization': 'Bearer $kasToken'}))).data as List;
    final mineId = msgs.firstWhere((m) => (m['body'] as String).contains('reviewing now'))['id'];
    await dio.put(
      '/messages/$mineId/reaction',
      data: {'emoji': '😂'},
      options: Options(headers: {'Authorization': 'Bearer $kasToken'}),
    );
    await waitFor(tester, find.byKey(const Key('chip-Haha')));
    await shot('m09b-reactions');
    await tester.tap(find.byKey(const Key('chip-Haha')));
    await waitFor(tester, find.text('Reactions'));
    expect(find.text('Kasun Silva'), findsWidgets);
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);
    await tester.tap(find.byKey(const Key('chip-Like')));
    await settle(tester, 800);
    expect(find.byKey(const Key('chip-Like')), findsNothing);

    // reply + @mention: tap a message → Reply; type @Kas → pick from the list; send
    await tester.tap(find.text('Sent you the draft just now.'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('reply-button')));
    await waitFor(tester, find.text('Replying to Kasun Silva'));
    final field = find.widgetWithText(TextField, 'Write a message…');
    await type(tester, 'Write a message…', 'Will check, @Kas');
    await waitFor(tester, find.byKey(const Key('mention-Kasun Silva')));
    await tester.tap(find.byKey(const Key('mention-Kasun Silva')));
    await settle(tester);
    expect(tester.widget<TextField>(field).controller!.text, 'Will check, @Kasun Silva ');
    tester.widget<TextField>(field).controller!.text = 'Will check, @Kasun Silva thanks';
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, find.text('Will check, @Kasun Silva thanks', findRichText: true));
    for (var i = 0; i < 50 && find.text('Replying to Kasun Silva').evaluate().isNotEmpty; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.text('Replying to Kasun Silva'), findsNothing);
    final sent =
        ((await dio.get('/conversations/$dmId/messages', options: Options(headers: {'Authorization': 'Bearer $kasToken'}))).data as List)
            .last;
    expect(sent['body'], contains('@[Kasun Silva]('));
    expect(sent['reply_to']['body'], 'Sent you the draft just now.');
    await shot('m09c-reply-mention');
    // tapping the mention opens the profile sheet
    final rich = find.text('Will check, @Kasun Silva thanks', findRichText: true);
    final box = tester.getRect(rich);
    await tester.tapAt(Offset(box.left + box.width * 0.55, box.center.dy));
    await waitFor(tester, find.text('kasun@prime.lk'));
    await shot('m09d-profile');
    expect(find.text('Message'), findsWidgets);
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);

    // forward: tap a message → Forward → pick the main chat → send (the original, not the quote of it)
    await tester.tap(find.byWidgetPredicate((w) => w is Text && w.data == 'Sent you the draft just now.' && w.style?.fontSize == 16.5));
    await settle(tester);
    await tester.tap(find.byKey(const Key('forward-button')));
    await waitFor(tester, find.text('Forward to…'));
    await tester.tap(find.byKey(const Key('fwd-Prime — Main chat')));
    await settle(tester);
    expect(find.text('Forward to 1'), findsOneWidget);
    await shot('m09e-forward');
    await tester.tap(find.byType(FloatingActionButton).last);
    await waitFor(tester, find.text('Forwarded to 1 chat'));
    final mainMsgs = (await dio.get('/conversations', options: Options(headers: {'Authorization': 'Bearer $kasToken'}))).data as List;
    final mainId = mainMsgs.firstWhere((c) => c['kind'] == 'main')['id'];
    final last =
        ((await dio.get('/conversations/$mainId/messages', options: Options(headers: {'Authorization': 'Bearer $kasToken'}))).data as List)
            .last;
    expect(last['forwarded'], isTrue);
    expect(last['body'], 'Sent you the draft just now.');

    // long-press menu: reactions on top, Reply / Forward / Copy; Delete only on my own messages
    final original = find.byWidgetPredicate((w) => w is Text && w.data == 'Sent you the draft just now.' && w.style?.fontSize == 16.5);
    await tester.longPress(original);
    await waitFor(tester, find.byKey(const Key('menu-react-Question')));
    expect(find.text('Reply'), findsOneWidget);
    expect(find.text('Forward'), findsOneWidget);
    expect(find.text('Copy text'), findsOneWidget);
    expect(find.text('Delete'), findsNothing);
    await shot('m09f-long-press-menu');
    await tester.tap(find.byKey(const Key('menu-react-Question')));
    await waitFor(tester, find.byKey(const Key('chip-Question')));
    await settle(tester, 800); // let the menu finish closing
    ScaffoldMessenger.of(tester.element(find.byType(Scaffold).last)).clearSnackBars(); // 'Forwarded…' covers the composer
    await settle(tester, 400);
    await type(tester, 'Write a message…', 'Oops, wrong chat');
    await tester.tap(find.byTooltip('Send'));
    final oops = find.byWidgetPredicate((w) => w is Text && w.data == 'Oops, wrong chat' && w.style?.fontSize == 16.5);
    await waitFor(tester, oops);
    await tester.longPress(oops);
    await waitFor(tester, find.text('Delete'));
    expect(find.byKey(const Key('menu-react-Like')), findsOneWidget);
    expect(find.text('Edit'), findsOneWidget);
    await tester.tap(find.text('Delete'));
    await settle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
    await waitFor(tester, find.text('This message was deleted'));

    // names and pictures open the profile sheet: chat header and the sender's picture
    await tester.tap(find.descendant(of: find.byType(AppBar), matching: find.text('Kasun Silva')));
    await waitFor(tester, find.text('kasun@prime.lk'));
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);
    expect(find.text('kasun@prime.lk'), findsNothing);
    await tester.tap(
      find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('msg-avatar-')).first,
    );
    await waitFor(tester, find.text('kasun@prime.lk'));
    await tester.tapAt(const Offset(200, 60));
    await settle(tester);
    await back(tester);
    await settle(tester);
    debugPrint('ok  live chat, seen ticks, message info, reactions, reply + mention, profile, forward, long-press menu, tap names');

    // ---------- users, alerts, dark theme ----------
    await tester.tap(find.text('Users'));
    await waitFor(tester, find.text('Kasun Silva'));
    // Kasun has a profile picture (seeded): it shows instead of his initials
    final photo = find.byWidgetPredicate((w) => w is CircleAvatar && w.backgroundImage is MemoryImage);
    await waitFor(tester, photo);
    await shot('m10-users');
    await tester.tap(find.text('Alerts'));
    await waitFor(tester, find.text('Notifications'));
    await tester.tap(find.text('Settings'));
    await waitFor(tester, find.text('APPEARANCE'));
    // my own photo (the picker can't run in a test, so upload through the same call the sheet uses)
    final st = tester.element(find.byType(Scaffold).first).read<AppState>();
    expect(st.user!.avatarVersion, isNull);
    await api.setAvatar(
      'me.png',
      base64Decode('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGM4YWNDEmIY1TCqYfhqAACrxkAQIqaBzAAAAABJRU5ErkJggg=='),
    );
    await st.reloadMe();
    await settle(tester, 800);
    expect(st.user!.avatarVersion, isNotNull);
    expect(find.descendant(of: find.byKey(const Key('change-photo')), matching: photo), findsOneWidget);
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

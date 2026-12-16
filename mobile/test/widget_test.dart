import 'package:dio/dio.dart' show CancelToken;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:prime_mobile/models.dart';
import 'package:prime_mobile/screens/qr_login_screen.dart';
import 'package:prime_mobile/util.dart';
import 'package:prime_mobile/widgets/file_widgets.dart';

void main() {
  testWidgets('file card shows download progress and can cancel it', (tester) async {
    final a = Attachment.fromJson({
      'id': 'f1',
      'file_name': 'site-survey.pdf',
      'mime_type': 'application/pdf',
      'size_bytes': 6 * 1024 * 1024,
      'created_at': 1,
      'uploader': {'id': 'u1', 'full_name': 'Mala Perera'},
    });
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: Center(child: FileTile(a)))));
    expect(find.byKey(const Key('download-f1')), findsNothing);
    expect(find.byIcon(Icons.more_vert), findsOneWidget);

    final token = CancelToken();
    activeDownloads.value = {'f1': DownloadState(1536 * 1024, 6 * 1024 * 1024, token)};
    await tester.pump();
    expect(find.byKey(const Key('download-f1')), findsOneWidget);
    expect(find.text('1.5 MB of 6.0 MB · 25%'), findsOneWidget);
    final bar = tester.widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator));
    expect(bar.value, closeTo(0.25, 0.001));
    expect(find.byIcon(Icons.more_vert), findsNothing); // menu swapped for Cancel while downloading

    await tester.tap(find.byTooltip('Cancel download'));
    expect(token.isCancelled, isTrue);

    activeDownloads.value = {};
    await tester.pump();
    expect(find.byKey(const Key('download-f1')), findsNothing);
    expect(find.byIcon(Icons.more_vert), findsOneWidget);
  });

  test('formatting helpers', () {
    expect(initials('Kasun Silva'), 'KS');
    expect(initials('mala'), 'M');
    expect(fmtSize(512), '512 B');
    expect(fmtSize(21 * 1024 * 1024), '21 MB');
    final now = DateTime.now().millisecondsSinceEpoch;
    expect(fmtRelative(now + 3 * 86400000 + 1000), 'in 3 days');
    expect(fmtRelative(now - 2 * 3600000), '2 hours ago');
  });

  test('parses a task detail from the server', () {
    final t = TaskDetail.fromJson({
      'id': 't1',
      'title': 'Budget',
      'priority': 'high',
      'status': 'overdue',
      'deadline': 1,
      'created_at': 1,
      'updated_at': 1,
      'created_by': {'id': 'u1', 'full_name': 'Mala Perera'},
      'assignees': [
        {'id': 'u2', 'full_name': 'Kasun'},
      ],
      'watcher_count': 0,
      'description': '',
      'watchers': [],
      'conversation_id': 'c1',
      'attachments': [],
      'history': [],
      'can_edit': true,
      'can_change_status': true,
      'can_delete': false,
    });
    expect(t.status, 'overdue');
    expect(t.assignees.single.fullName, 'Kasun');
    expect(t.canDelete, false);
  });

  test('reads the desktop sign-in QR code', () {
    final r = parseLoginQr('primeprojects24://login?server=http%3A%2F%2F192.168.1.25%3A8080&token=abc123');
    expect(r?.server, 'http://192.168.1.25:8080');
    expect(r?.token, 'abc123');
    expect(parseLoginQr('https://example.com'), isNull);
    expect(parseLoginQr('primeprojects24://login?server=x'), isNull);
  });
}

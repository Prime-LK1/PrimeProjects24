// Alerts tab: task assignments, status changes, new sign-ups, file-expiry warnings.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../live.dart';
import '../models.dart';
import '../util.dart';
import 'chat_view.dart';
import 'task_detail_screen.dart';
import 'users_screen.dart';

class NotificationsScreen extends StatefulWidget {
  const NotificationsScreen({super.key});
  @override
  State<NotificationsScreen> createState() => _NotificationsScreenState();
}

class _NotificationsScreenState extends State<NotificationsScreen> {
  List<AppNotification>? items;
  bool unreadOnly = false;
  StreamSubscription? _live;

  @override
  void initState() {
    super.initState();
    _load();
    _live = live.events.listen((e) {
      if (e['type'] == 'notification_new') _load();
    });
  }

  @override
  void dispose() {
    _live?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final r = await api.get('/notifications?limit=100${unreadOnly ? '&unread_only=true' : ''}') as List;
      if (mounted) setState(() => items = r.map((e) => AppNotification.fromJson(e)).toList());
    } catch (e) {
      if (mounted) toastError(context, e);
    }
  }

  Future<void> _readAll() async {
    final s = context.read<AppState>();
    await guard(context, () => api.post('/notifications/read-all'));
    s.notifUnread = 0;
    s.loadNotifCount().catchError((_) {});
    _load();
  }

  void _open(AppNotification n) {
    final s = context.read<AppState>();
    if (n.readAt == null) {
      setState(() => n.readAt = DateTime.now().millisecondsSinceEpoch);
      api.post('/notifications/${n.id}/read').then((_) => s.loadNotifCount()).catchError((_) {});
    }
    final nav = Navigator.of(context);
    if (n.data['task_id'] != null) {
      nav.push(MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: n.data['task_id'])));
    } else if (n.data['conversation_id'] != null) {
      nav.push(MaterialPageRoute(builder: (_) => ChatScreen(conversationId: n.data['conversation_id'])));
    } else if (n.kind == 'user_signup' && s.canManageUsers) {
      nav.push(MaterialPageRoute(builder: (_) => const UsersScreen(standalone: true)));
    }
  }

  IconData _icon(String kind) => switch (kind) {
    'user_signup' => Icons.person_add_alt,
    'file_expiry' => Icons.attach_file,
    _ => Icons.task_alt,
  };

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('Notifications'),
        actions: [
          IconButton(
            tooltip: unreadOnly ? 'Show all' : 'Unread only',
            icon: Icon(unreadOnly ? Icons.filter_alt : Icons.filter_alt_outlined),
            onPressed: () {
              setState(() => unreadOnly = !unreadOnly);
              _load();
            },
          ),
          IconButton(tooltip: 'Mark all as read', icon: const Icon(Icons.done_all), onPressed: _readAll),
        ],
      ),
      body: RefreshIndicator(
        onRefresh: _load,
        child: items == null
            ? const Center(child: CircularProgressIndicator())
            : items!.isEmpty
            ? ListView(children: [EmptyState(Icons.notifications_none, unreadOnly ? 'You\'re all caught up.' : 'No notifications yet.')])
            : ListView.separated(
                itemCount: items!.length,
                separatorBuilder: (_, _) => const Divider(height: 1),
                itemBuilder: (_, i) {
                  final n = items![i];
                  final unread = n.readAt == null;
                  return ListTile(
                    tileColor: Theme.of(context).colorScheme.surface,
                    leading: CircleAvatar(
                      backgroundColor: unread ? Theme.of(context).colorScheme.primary : surface3(context),
                      child: Icon(_icon(n.kind), size: 18, color: unread ? Colors.white : muted(context)),
                    ),
                    title: Text(n.title, style: TextStyle(fontWeight: unread ? FontWeight.w700 : FontWeight.w500)),
                    subtitle: Text(n.body),
                    trailing: Text(fmtShort(n.createdAt), style: TextStyle(fontSize: 12, color: muted(context))),
                    onTap: () => _open(n),
                  );
                },
              ),
      ),
    );
  }
}

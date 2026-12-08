// Bottom-tab shell: Tasks, Chats, Notifications, (Users), Settings.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../widgets/link_text.dart';
import '../app_state.dart';
import 'chat_view.dart';
import 'chats_screen.dart';
import 'notifications_screen.dart';
import 'settings_screen.dart';
import 'task_detail_screen.dart';
import 'tasks_screen.dart';
import 'users_screen.dart';

class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});
  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int tab = 0;
  StreamSubscription? _nav;

  @override
  void initState() {
    super.initState();
    _nav = context.read<AppState>().navigateTo.stream.listen(_openTarget);
  }

  @override
  void dispose() {
    _nav?.cancel();
    super.dispose();
  }

  /// Opens what a tapped notification points to.
  void _openTarget(Map<String, dynamic> data) {
    final nav = Navigator.of(context);
    if (data['task_id'] != null) {
      nav.push(MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: data['task_id'])));
    } else if (data['conversation_id'] != null) {
      nav.push(MaterialPageRoute(builder: (_) => ChatScreen(conversationId: data['conversation_id'])));
    } else if (data['kind'] == 'user_signup' && context.read<AppState>().canManageUsers) {
      nav.push(MaterialPageRoute(builder: (_) => const UsersScreen(standalone: true)));
    } else if (data.containsKey('update')) {
      final u = context.read<AppState>().update;
      if (u != null) openDownloadPage('${u['download_url']}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final pages = <(Widget, NavigationDestination)>[
      (
        const TasksScreen(),
        const NavigationDestination(icon: Icon(Icons.task_alt_outlined), selectedIcon: Icon(Icons.task_alt), label: 'Tasks'),
      ),
      (
        const ChatsScreen(),
        NavigationDestination(
          icon: Badge(isLabelVisible: s.chatUnread > 0, label: Text('${s.chatUnread}'), child: const Icon(Icons.chat_bubble_outline)),
          selectedIcon: Badge(isLabelVisible: s.chatUnread > 0, label: Text('${s.chatUnread}'), child: const Icon(Icons.chat_bubble)),
          label: 'Chats',
        ),
      ),
      (
        const NotificationsScreen(),
        NavigationDestination(
          icon: Badge(isLabelVisible: s.notifUnread > 0, label: Text('${s.notifUnread}'), child: const Icon(Icons.notifications_none)),
          selectedIcon: Badge(isLabelVisible: s.notifUnread > 0, label: Text('${s.notifUnread}'), child: const Icon(Icons.notifications)),
          label: 'Alerts',
        ),
      ),
      if (s.canViewUsers)
        (
          const UsersScreen(),
          const NavigationDestination(icon: Icon(Icons.people_outline), selectedIcon: Icon(Icons.people), label: 'Users'),
        ),
      (
        const SettingsScreen(),
        const NavigationDestination(icon: Icon(Icons.settings_outlined), selectedIcon: Icon(Icons.settings), label: 'Settings'),
      ),
    ];
    final i = tab.clamp(0, pages.length - 1);
    return Scaffold(
      body: IndexedStack(index: i, children: [for (final p in pages) p.$1]),
      bottomNavigationBar: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (s.update != null && !s.updateDismissed) _UpdateBanner(s),
          NavigationBar(
            selectedIndex: i,
            onDestinationSelected: (v) => setState(() => tab = v),
            destinations: [for (final p in pages) p.$2],
          ),
        ],
      ),
    );
  }
}

/// Opens the download page (README → Downloads) in the phone's browser.
Future<void> openDownloadPage(String url) => openLink(url);

class _UpdateBanner extends StatelessWidget {
  const _UpdateBanner(this.s);
  final AppState s;

  @override
  Widget build(BuildContext context) {
    final u = s.update!;
    final cs = Theme.of(context).colorScheme;
    return Material(
      color: cs.primaryContainer,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 8, 6, 8),
        child: Row(
          children: [
            Icon(Icons.system_update, color: cs.onPrimaryContainer),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                'Version ${u['version']} is available',
                style: TextStyle(color: cs.onPrimaryContainer, fontWeight: FontWeight.w600),
              ),
            ),
            TextButton(onPressed: s.dismissUpdate, child: const Text('Later')),
            FilledButton(onPressed: () => openDownloadPage('${u['download_url']}'), child: const Text('Download')),
          ],
        ),
      ),
    );
  }
}

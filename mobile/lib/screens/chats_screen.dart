// Chats tab: main chat, groups, direct chats and task chats.
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../widgets/mentions.dart';
import '../api.dart';
import '../app_state.dart';
import '../models.dart';
import '../util.dart';
import '../widgets/user_picker.dart';
import 'chat_view.dart';

class ChatsScreen extends StatefulWidget {
  const ChatsScreen({super.key});
  @override
  State<ChatsScreen> createState() => _ChatsScreenState();
}

class _ChatsScreenState extends State<ChatsScreen> {
  String filter = 'all', q = '';

  String _preview(AppState s, Conversation c) {
    final m = c.lastMessage;
    if (m == null) return 'No messages yet';
    if (m.deleted) return 'Message deleted';
    final text = m.body.isNotEmpty ? plainMentions(m.body) : '📎 ${m.attachments.map((a) => a.fileName).join(', ')}';
    if (m.isSystem) return text;
    final who = s.isMe(m.sender?.id)
        ? 'You'
        : c.kind == 'direct'
        ? ''
        : (m.sender?.fullName.split(' ').first ?? '');
    return who.isEmpty ? text : '$who: $text';
  }

  void _open(String id) => Navigator.push(context, MaterialPageRoute(builder: (_) => ChatScreen(conversationId: id)));

  Future<void> _newDirect() async {
    final s = context.read<AppState>();
    final r = await pickUsers(context, title: 'New direct chat', users: s.activeUsers.where((u) => !s.isMe(u.id)).toList(), single: true);
    if (r == null || r.isEmpty || !mounted) return;
    final c = await guard(context, () => api.post('/conversations/direct', {'user_id': r.first}));
    if (c != null && mounted) {
      s.loadConvsSoon();
      _open(c['id']);
    }
  }

  Future<void> _newGroup() async {
    final s = context.read<AppState>();
    final name = TextEditingController();
    var members = <String>[];
    final ok = await Navigator.push<bool>(
      context,
      MaterialPageRoute(
        fullscreenDialog: true,
        builder: (c) => StatefulBuilder(
          builder: (c, set) => Scaffold(
            appBar: AppBar(title: const Text('New group chat')),
            body: ListView(
              padding: const EdgeInsets.all(16),
              children: [
                TextField(
                  controller: name,
                  autofocus: true,
                  decoration: const InputDecoration(labelText: 'Group name', hintText: 'e.g. Site team'),
                ),
                const SizedBox(height: 16),
                PeopleField(
                  label: 'Members',
                  pool: s.activeUsers.where((u) => !s.isMe(u.id)).toList(),
                  value: members,
                  onChanged: (v) => set(() => members = v),
                ),
                const SizedBox(height: 24),
                FilledButton(onPressed: () => Navigator.pop(c, true), child: const Text('Create group')),
              ],
            ),
          ),
        ),
      ),
    );
    if (ok != true || !mounted) return;
    final c = await guard(context, () => api.post('/conversations/group', {'name': name.text, 'member_ids': members}));
    if (c != null && mounted) {
      s.loadConvsSoon();
      _open(c['id']);
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final items = s.convs
        .where(
          (c) =>
              (filter == 'all' || c.kind == filter || (filter == 'group' && c.kind == 'main')) &&
              (q.isEmpty || c.name.toLowerCase().contains(q)),
        )
        .toList();
    return Scaffold(
      appBar: AppBar(title: const Text('Chats')),
      floatingActionButton: FloatingActionButton(
        heroTag: 'fab-chats',
        tooltip: 'New chat',
        onPressed: () => showModalBottomSheet(
          context: context,
          builder: (c) => SafeArea(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                ListTile(
                  leading: const Icon(Icons.person_outline),
                  title: const Text('New direct chat'),
                  onTap: () {
                    Navigator.pop(c);
                    _newDirect();
                  },
                ),
                ListTile(
                  leading: const Icon(Icons.group_outlined),
                  title: const Text('New group chat'),
                  onTap: () {
                    Navigator.pop(c);
                    _newGroup();
                  },
                ),
              ],
            ),
          ),
        ),
        child: const Icon(Icons.edit_square),
      ),
      body: Column(
        children: [
          Material(
            color: Theme.of(context).colorScheme.surface,
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 10, 12, 4),
                  child: TextField(
                    decoration: const InputDecoration(prefixIcon: Icon(Icons.search), hintText: 'Search chats…', isDense: true),
                    onChanged: (v) => setState(() => q = v.trim().toLowerCase()),
                  ),
                ),
                SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                  child: Row(
                    children: [
                      for (final f in const {'all': 'All', 'direct': 'Direct', 'group': 'Groups', 'task': 'Tasks'}.entries)
                        Padding(
                          padding: const EdgeInsets.only(right: 6),
                          child: ChoiceChip(
                            label: Text(f.value),
                            selected: filter == f.key,
                            labelStyle: TextStyle(color: filter == f.key ? Colors.white : null),
                            onSelected: (_) => setState(() => filter = f.key),
                          ),
                        ),
                    ],
                  ),
                ),
                const Divider(height: 1),
              ],
            ),
          ),
          Expanded(
            child: RefreshIndicator(
              onRefresh: s.loadConvs,
              child: items.isEmpty
                  ? ListView(
                      children: [EmptyState(Icons.chat_bubble_outline, q.isNotEmpty ? 'No chats match your search.' : 'No chats yet.')],
                    )
                  : ListView.separated(
                      padding: const EdgeInsets.only(bottom: 90),
                      itemCount: items.length,
                      separatorBuilder: (_, _) => const Divider(height: 1, indent: 82),
                      itemBuilder: (_, i) {
                        final c = items[i];
                        final online = c.kind == 'direct' && (s.userById(c.otherUser?.id ?? '')?.online ?? false);
                        return ListTile(
                          key: Key('chat-tile-${c.id}'),
                          tileColor: Theme.of(context).colorScheme.surface,
                          contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
                          minVerticalPadding: 10,
                          horizontalTitleGap: 14,
                          leading: c.kind == 'direct'
                              ? Stack(
                                  children: [
                                    Avatar(c.otherUser, size: 54),
                                    if (online)
                                      Positioned(
                                        right: 1,
                                        bottom: 1,
                                        child: Container(
                                          width: 13,
                                          height: 13,
                                          decoration: BoxDecoration(
                                            color: const Color(0xFF31A24C),
                                            shape: BoxShape.circle,
                                            border: Border.all(color: Theme.of(context).colorScheme.surface, width: 2),
                                          ),
                                        ),
                                      ),
                                  ],
                                )
                              : Avatar(
                                  null,
                                  size: 54,
                                  text: c.kind == 'main'
                                      ? 'P'
                                      : c.kind == 'task'
                                      ? 'T'
                                      : '#',
                                  color: c.kind == 'task' ? const Color(0xFF555555) : null,
                                ),
                          title: Row(
                            children: [
                              Expanded(
                                child: Text(
                                  c.name,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(fontSize: 16.5, fontWeight: c.unreadCount > 0 ? FontWeight.w700 : FontWeight.w600),
                                ),
                              ),
                              Text(fmtShort(c.lastActivityAt), style: TextStyle(fontSize: 12, color: muted(context))),
                            ],
                          ),
                          subtitle: Row(
                            children: [
                              Expanded(
                                child: Padding(
                                  padding: const EdgeInsets.only(top: 3),
                                  child: Text(
                                    _preview(s, c),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(fontSize: 14),
                                  ),
                                ),
                              ),
                              if (c.muted) Icon(Icons.notifications_off_outlined, size: 15, color: muted(context)),
                              const SizedBox(width: 4),
                              Badge2(c.unreadCount),
                            ],
                          ),
                          onTap: () => _open(c.id),
                        );
                      },
                    ),
            ),
          ),
        ],
      ),
    );
  }
}

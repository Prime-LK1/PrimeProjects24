// Forward a message: pick chats (and people without a chat yet), then send copies.
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';
import '../widgets/mentions.dart';

const _kindLabel = {'main': 'Everyone', 'group': 'Group', 'task': 'Task chat', 'direct': 'Direct chat'};

class ForwardScreen extends StatefulWidget {
  const ForwardScreen({super.key, required this.message});
  final Message message;

  @override
  State<ForwardScreen> createState() => _ForwardScreenState();
}

class _ForwardScreenState extends State<ForwardScreen> {
  final picked = <String>{}; // "c:<conversation id>" or "u:<user id>" (direct chat made on send)
  String q = '';
  bool busy = false;

  Future<void> _send() async {
    if (picked.isEmpty) return toast(context, 'Choose at least one chat');
    if (picked.length > 20) return toast(context, 'You can forward to at most 20 chats at once');
    setState(() => busy = true);
    final r = await guard(context, () async {
      final ids = <String>[];
      for (final k in picked) {
        ids.add(k.startsWith('c:') ? k.substring(2) : (await api.post('/conversations/direct', {'user_id': k.substring(2)}))['id']);
      }
      return api.post('/messages/${widget.message.id}/forward', {'conversation_ids': ids});
    });
    if (!mounted) return;
    setState(() => busy = false);
    if (r == null) return;
    final n = r['forwarded'];
    context.read<AppState>().loadConvs().catchError((_) {});
    Navigator.pop(context);
    toast(context, 'Forwarded to $n chat${n == 1 ? '' : 's'}');
  }

  Widget _row(String key, Widget leading, String title, String sub) => CheckboxListTile(
    key: Key('fwd-$title'),
    value: picked.contains(key),
    onChanged: (v) => setState(() => v == true ? picked.add(key) : picked.remove(key)),
    secondary: leading,
    title: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
    subtitle: Text(sub),
    controlAffinity: ListTileControlAffinity.trailing,
  );

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final m = widget.message;
    final query = q.trim().toLowerCase();
    final directWith = s.convs.where((c) => c.kind == 'direct' && c.otherUser != null).map((c) => c.otherUser!.id).toSet();
    final chats = s.convs.where((c) => query.isEmpty || c.name.toLowerCase().contains(query)).toList();
    final people = s.activeUsers
        .where((u) => !s.isMe(u.id) && !directWith.contains(u.id) && (query.isEmpty || u.fullName.toLowerCase().contains(query)))
        .toList();
    final preview = m.body.isNotEmpty ? plainMentions(m.body) : '📎 ${m.attachments.map((a) => a.fileName).join(', ')}';
    Widget chatIcon(Conversation c) => c.kind == 'direct'
        ? Avatar(c.otherUser, size: 38)
        : Avatar(
            null,
            size: 38,
            text: c.kind == 'main' ? 'P' : (c.kind == 'task' ? 'T' : '#'),
            color: c.kind == 'task' ? const Color(0xFF555555) : Brand.maroon,
          );
    return Scaffold(
      appBar: AppBar(title: Text(picked.isEmpty ? 'Forward to…' : 'Forward to ${picked.length}')),
      body: Column(
        children: [
          Container(
            width: double.infinity,
            margin: const EdgeInsets.fromLTRB(12, 10, 12, 6),
            padding: const EdgeInsets.fromLTRB(10, 8, 10, 8),
            decoration: BoxDecoration(
              color: surface3(context),
              border: const Border(left: BorderSide(color: Brand.maroon, width: 3)),
              borderRadius: const BorderRadius.horizontal(right: Radius.circular(8)),
            ),
            child: Text(preview, maxLines: 3, overflow: TextOverflow.ellipsis),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: TextField(
              decoration: const InputDecoration(prefixIcon: Icon(Icons.search), hintText: 'Search chats and people…'),
              onChanged: (v) => setState(() => q = v),
            ),
          ),
          Expanded(
            child: ListView(
              children: [
                if (chats.isNotEmpty) const Padding(padding: EdgeInsets.only(left: 16), child: SectionTitle('Chats')),
                for (final c in chats) _row('c:${c.id}', chatIcon(c), c.name, _kindLabel[c.kind] ?? ''),
                if (people.isNotEmpty) const Padding(padding: EdgeInsets.only(left: 16), child: SectionTitle('People')),
                for (final u in people) _row('u:${u.id}', Avatar(u.ref, size: 38), u.fullName, 'New direct chat'),
                if (chats.isEmpty && people.isEmpty)
                  const Padding(
                    padding: EdgeInsets.all(24),
                    child: Center(child: Text('Nothing matches your search.')),
                  ),
              ],
            ),
          ),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'fab-forward',
        onPressed: busy ? null : _send,
        icon: busy ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2)) : const Icon(Icons.send),
        label: const Text('Forward'),
      ),
    );
  }
}

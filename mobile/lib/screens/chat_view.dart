// A conversation: messages, files, typing, read receipts (✓ / ✓✓ / seen by), composer.
// ChatScreen wraps ChatView with a header; the task page embeds ChatView directly.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../live.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';
import '../widgets/file_widgets.dart';
import '../widgets/user_picker.dart';
import 'task_detail_screen.dart';

class ChatScreen extends StatefulWidget {
  final String conversationId;
  const ChatScreen({super.key, required this.conversationId});
  @override
  State<ChatScreen> createState() => _ChatScreenState();
}

class _ChatScreenState extends State<ChatScreen> {
  ConversationDetail? d;

  Future<void> _toggleMute() async {
    final c = d!;
    final ok = await guard(context, () => api.post('/conversations/${c.id}/mute', {'muted': !c.muted}));
    if (ok != null && mounted) {
      setState(() => c.muted = !c.muted);
      context.read<AppState>().loadConvsSoon();
      toast(context, c.muted ? 'Notifications muted for this chat' : 'Notifications on');
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = d;
    final sub = c == null
        ? ''
        : switch (c.kind) {
            'direct' => 'Direct chat',
            'main' => 'Everyone · ${c.memberCount} members',
            'task' => 'Task chat',
            _ => '${c.memberCount} members',
          };
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: Row(
          children: [
            if (c != null)
              c.kind == 'direct'
                  ? Avatar(c.otherUser, size: 34)
                  : Avatar(
                      null,
                      size: 34,
                      text: c.kind == 'main'
                          ? 'P'
                          : c.kind == 'task'
                          ? 'T'
                          : '#',
                      color: Colors.white24,
                    ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(c?.name ?? 'Chat', maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 17)),
                  if (sub.isNotEmpty) Text(sub, style: const TextStyle(fontSize: 12, color: Colors.white70)),
                ],
              ),
            ),
          ],
        ),
        actions: [
          if (c?.kind == 'task' && c?.taskId != null)
            IconButton(
              tooltip: 'Open task',
              icon: const Icon(Icons.task_alt),
              onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: c!.taskId!))),
            ),
          if (c != null && c.isMember)
            IconButton(
              tooltip: c.muted ? 'Unmute notifications' : 'Mute notifications',
              icon: Icon(c.muted ? Icons.notifications_off_outlined : Icons.notifications_none),
              onPressed: _toggleMute,
            ),
          if (c != null && c.kind != 'direct')
            IconButton(
              tooltip: 'Members',
              icon: const Icon(Icons.people_outline),
              onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => MembersScreen(conversationId: c.id))),
            ),
        ],
      ),
      body: ChatView(conversationId: widget.conversationId, onDetail: (x) => setState(() => d = x)),
    );
  }
}

/// Row types in the message list.
sealed class _Row {}

class _DayRow extends _Row {
  final String label;
  _DayRow(this.label);
}

class _MsgRow extends _Row {
  final Message m;
  final bool cont;
  _MsgRow(this.m, this.cont);
}

class _SeenRow extends _Row {
  final Message m;
  _SeenRow(this.m);
}

class ChatView extends StatefulWidget {
  final String conversationId;
  final ValueChanged<ConversationDetail>? onDetail;
  const ChatView({super.key, required this.conversationId, this.onDetail});
  @override
  State<ChatView> createState() => _ChatViewState();
}

class _ChatViewState extends State<ChatView> {
  static const page = 50;
  ConversationDetail? d;
  List<Message> messages = [];
  bool loading = true, allLoaded = false, loadingOlder = false, sending = false;
  String? error, typing;
  final text = TextEditingController();
  final scroll = ScrollController();
  final uploads = <UploadItem>[];
  final _subs = <StreamSubscription>[];
  Timer? _typingTimer;
  int _lastTypingSent = 0;
  late final AppState app = context.read<AppState>();

  String get id => widget.conversationId;

  @override
  void initState() {
    super.initState();
    app.openConversation = id;
    _load();
    scroll.addListener(() {
      if (scroll.position.pixels > scroll.position.maxScrollExtent - 300) _loadOlder();
    });
    _subs.add(live.events.listen(_onEvent));
  }

  @override
  void dispose() {
    for (final s in _subs) {
      s.cancel();
    }
    _typingTimer?.cancel();
    if (app.openConversation == id) app.openConversation = null;
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final r = await Future.wait([api.get('/conversations/$id'), api.get('/conversations/$id/messages?limit=$page')]);
      if (!mounted) return;
      setState(() {
        d = ConversationDetail.fromJson(r[0]);
        messages = (r[1] as List).map((e) => Message.fromJson(e)).toList();
        allLoaded = messages.length < page;
        loading = false;
      });
      widget.onDetail?.call(d!);
      _markRead();
    } catch (e) {
      if (mounted) {
        setState(() {
          error = e.toString();
          loading = false;
        });
      }
    }
  }

  Future<void> _reloadDetail() async {
    try {
      final x = ConversationDetail.fromJson(await api.get('/conversations/$id'));
      if (mounted) setState(() => d = x);
      widget.onDetail?.call(x);
    } catch (_) {}
  }

  Future<void> _loadOlder() async {
    if (allLoaded || loadingOlder || messages.isEmpty) return;
    loadingOlder = true;
    try {
      final older = (await api.get('/conversations/$id/messages?limit=$page&before=${messages.first.createdAt}') as List)
          .map((e) => Message.fromJson(e))
          .toList();
      if (mounted) {
        setState(() {
          allLoaded = older.length < page;
          messages = [...older, ...messages];
        });
      }
    } catch (_) {}
    loadingOlder = false;
  }

  void _markRead() {
    if (d == null || !d!.isMember || !app.foreground) return;
    app.markConversationRead(id);
    api.post('/conversations/$id/read').catchError((_) => null);
  }

  void _onEvent(Map<String, dynamic> e) {
    if (!mounted) return;
    switch (e['type']) {
      case 'message_new':
        final m = Message.fromJson(e['message']);
        if (m.conversationId != id || messages.any((x) => x.id == m.id)) return;
        setState(() {
          messages.add(m);
          typing = null;
        });
        _markRead();
      case 'message_updated':
        final m = Message.fromJson(e['message']);
        final i = messages.indexWhere((x) => x.id == m.id);
        if (i >= 0) setState(() => messages[i] = m);
      case 'typing':
        if (e['conversation_id'] != id) return;
        setState(() => typing = '${e['user']['full_name']} is typing…');
        _typingTimer?.cancel();
        _typingTimer = Timer(const Duration(seconds: 4), () {
          if (mounted) setState(() => typing = null);
        });
      case 'read':
        if (e['conversation_id'] != id || d == null) return;
        for (final m in d!.members) {
          if (m.user.id == e['user_id']) m.lastReadAt = (e['last_read_at'] as num).toInt();
        }
        setState(() {});
      case 'conversation_updated':
        if (e['conversation_id'] == id) _reloadDetail();
    }
  }

  // ---------- sending ----------
  Future<void> _attach() async {
    final files = await chooseFiles(context);
    for (final f in files) {
      final u = UploadItem(f);
      setState(() => uploads.add(u));
      api
          .upload(
            f.name,
            f.length,
            f.open,
            onProgress: (p) {
              if (mounted) setState(() => u.progress = p);
            },
          )
          .then((a) {
            if (mounted) setState(() => u.done = a);
          })
          .catchError((Object e) {
            if (mounted) {
              setState(() => u.failed = true);
              toastError(context, e);
            }
          });
    }
  }

  Future<void> _send() async {
    final body = text.text.trim();
    if (uploads.any((u) => u.done == null && !u.failed)) return toast(context, 'Please wait for the uploads to finish', error: true);
    final ids = uploads.where((u) => u.done != null).map((u) => u.done!.id).toList();
    if (body.isEmpty && ids.isEmpty) return;
    setState(() => sending = true);
    final r = await guard(
      context,
      () async => Message.fromJson(await api.post('/conversations/$id/messages', {'body': body, 'attachment_ids': ids})),
    );
    if (!mounted) return;
    setState(() {
      sending = false;
      if (r != null) {
        text.clear();
        uploads.clear();
        if (!messages.any((x) => x.id == r.id)) messages.add(r);
      }
    });
    if (scroll.hasClients) scroll.jumpTo(0);
  }

  void _onTyping(String _) {
    final now = DateTime.now().millisecondsSinceEpoch;
    if (now - _lastTypingSent > 3000) {
      _lastTypingSent = now;
      live.send({'type': 'typing', 'conversation_id': id});
    }
  }

  // ---------- read receipts ----------
  ({List<Member> recipients, List<Member> seen}) _readers(Message m) {
    final rec = (d?.members ?? []).where((x) => !app.isMe(x.user.id) && x.joinedAt <= m.createdAt).toList();
    return (recipients: rec, seen: rec.where((x) => x.lastReadAt >= m.createdAt).toList());
  }

  Future<void> _messageInfo(Message m) async {
    final r = await guard(context, () => api.get('/messages/${m.id}/receipts'));
    if (r == null || !mounted) return;
    final seen = (r['seen'] as List).map((e) => (UserRef.fromJson(e['user']), (e['seen_at'] as num).toInt())).toList();
    final notSeen = (r['not_seen'] as List).map((e) => UserRef.fromJson(e)).toList();
    final preview = m.body.isNotEmpty ? m.body : '📎 ${m.attachments.map((a) => a.fileName).join(', ')}';
    await showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (c) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.55,
        builder: (_, sc) => ListView(
          controller: sc,
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
          children: [
            Text('Message info', style: Theme.of(c).textTheme.titleLarge),
            const SizedBox(height: 10),
            Container(
              padding: const EdgeInsets.all(10),
              decoration: BoxDecoration(
                color: surface3(c),
                border: const Border(left: BorderSide(color: Brand.maroon, width: 3)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(preview, maxLines: 4, overflow: TextOverflow.ellipsis),
                  Text('Sent ${fmtDateTime(m.createdAt)}', style: TextStyle(fontSize: 12, color: muted(c))),
                ],
              ),
            ),
            const SizedBox(height: 14),
            SectionTitle('Seen by (${seen.length})'),
            if (seen.isEmpty) Text('Nobody has seen it yet.', style: TextStyle(color: muted(c))),
            for (final s in seen)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: Avatar(s.$1, size: 32),
                title: Text(s.$1.fullName),
                trailing: Text(fmtDateTime(s.$2), style: const TextStyle(fontSize: 12)),
              ),
            if (notSeen.isNotEmpty) ...[
              const SizedBox(height: 10),
              SectionTitle('Not seen yet (${notSeen.length})'),
              for (final u in notSeen)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: Avatar(u, size: 32),
                  title: Text(u.fullName, style: TextStyle(color: muted(c))),
                ),
            ],
          ],
        ),
      ),
    );
  }

  Future<void> _messageMenu(Message m) async {
    final mine = app.isMe(m.sender?.id);
    if (m.deleted || m.isSystem || !(mine || app.canManageUsers)) return;
    final v = await showModalBottomSheet<String>(
      context: context,
      builder: (c) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (mine)
              ListTile(
                leading: const Icon(Icons.visibility_outlined),
                title: const Text('Message info (seen by)'),
                onTap: () => Navigator.pop(c, 'info'),
              ),
            if (mine) ListTile(leading: const Icon(Icons.edit_outlined), title: const Text('Edit'), onTap: () => Navigator.pop(c, 'edit')),
            ListTile(
              leading: const Icon(Icons.delete_outline, color: Brand.overdue),
              title: const Text('Delete'),
              onTap: () => Navigator.pop(c, 'delete'),
            ),
          ],
        ),
      ),
    );
    if (!mounted || v == null) return;
    if (v == 'info') return _messageInfo(m);
    if (v == 'delete') {
      if (await confirm(
        context,
        'Delete message?',
        m.attachments.isNotEmpty ? 'The message and its files will be deleted from the server.' : 'This can\'t be undone.',
        ok: 'Delete',
        danger: true,
      )) {
        if (mounted) await guard(context, () => api.del('/messages/${m.id}'));
      }
      return;
    }
    final c = TextEditingController(text: m.body);
    final body = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Edit message'),
        content: TextField(controller: c, autofocus: true, minLines: 1, maxLines: 6),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: const Text('Save')),
        ],
      ),
    );
    if (body != null && mounted) await guard(context, () => api.patch('/messages/${m.id}', {'body': body}));
  }

  // ---------- rendering ----------
  List<_Row> _rows() {
    final rows = <_Row>[];
    Message? prev;
    for (final m in messages) {
      if (prev == null || fmtDay(prev.createdAt) != fmtDay(m.createdAt)) rows.add(_DayRow(fmtDay(m.createdAt)));
      final cont =
          prev != null &&
          !prev.isSystem &&
          !m.isSystem &&
          prev.sender?.id == m.sender?.id &&
          m.createdAt - prev.createdAt < 300000 &&
          fmtDay(prev.createdAt) == fmtDay(m.createdAt);
      rows.add(_MsgRow(m, cont));
      prev = m;
    }
    final last = messages.lastWhere((m) => !m.isSystem && !m.deleted, orElse: () => messages.isEmpty ? _dummy : messages.last);
    if (!identical(last, _dummy) && app.isMe(last.sender?.id) && _readers(last).seen.isNotEmpty) rows.add(_SeenRow(last));
    return rows;
  }

  static final _dummy = Message.fromJson({'id': '', 'conversation_id': '', 'kind': 'system', 'created_at': 0});

  Widget _seenLine(Message m) {
    final r = _readers(m);
    String text;
    if (d?.kind == 'direct') {
      text = 'Seen';
    } else if (r.seen.length == r.recipients.length) {
      text = 'Seen by everyone';
    } else {
      final names = r.seen.map((x) => x.user.fullName.split(' ').first).toList();
      text = 'Seen by ${names.take(3).join(', ')}${names.length > 3 ? ' +${names.length - 3}' : ''}';
    }
    return Align(
      alignment: Alignment.centerRight,
      child: InkWell(
        onTap: () => _messageInfo(m),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(4, 2, 4, 6),
          child: Text(text, style: TextStyle(fontSize: 11.5, color: muted(context))),
        ),
      ),
    );
  }

  Widget _bubble(Message m, bool cont) {
    if (m.isSystem) {
      return Center(
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: 6),
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 5),
          decoration: BoxDecoration(
            color: Theme.of(context).colorScheme.surface,
            border: Border.all(color: Theme.of(context).dividerColor),
            borderRadius: BorderRadius.circular(12),
          ),
          child: Text(
            m.body,
            textAlign: TextAlign.center,
            style: TextStyle(fontSize: 12, color: muted(context)),
          ),
        ),
      );
    }
    final mine = app.isMe(m.sender?.id);
    final dark = Theme.of(context).brightness == Brightness.dark;
    final bg = mine ? (dark ? const Color(0xFF6E2A2A) : Brand.maroon) : surface3(context);
    final fg = mine ? Colors.white : null;
    Widget? ticks;
    if (mine && !m.deleted) {
      final r = _readers(m);
      final all = r.recipients.isNotEmpty && r.seen.length == r.recipients.length;
      ticks = GestureDetector(
        onTap: () => _messageInfo(m),
        child: Text(
          r.seen.isEmpty ? ' ✓' : ' ✓✓',
          style: TextStyle(
            fontSize: 11,
            color: all ? Brand.seenBlue : Colors.white70,
            fontWeight: all ? FontWeight.w700 : null,
            letterSpacing: -2,
          ),
        ),
      );
    }
    final bubble = GestureDetector(
      onLongPress: () => _messageMenu(m),
      child: Container(
        constraints: BoxConstraints(maxWidth: MediaQuery.of(context).size.width * 0.75),
        padding: const EdgeInsets.fromLTRB(11, 7, 11, 6),
        decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(14)),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            if (!mine && !cont && d?.kind != 'direct')
              Text(
                m.sender?.fullName ?? '',
                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: dark ? const Color(0xFFD98080) : Brand.maroon),
              ),
            if (m.deleted)
              Text(
                'This message was deleted',
                style: TextStyle(fontStyle: FontStyle.italic, color: fg?.withValues(alpha: 0.8) ?? muted(context)),
              )
            else if (m.body.isNotEmpty)
              Text(m.body, style: TextStyle(color: fg, fontSize: 15, height: 1.3)),
            if (!m.deleted)
              for (final a in m.attachments)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: a.isImage
                      ? GestureDetector(onTap: () => openAttachment(context, a), child: AuthImage(a))
                      : FileTile(a, onBrand: mine),
                ),
            Align(
              alignment: Alignment.centerRight,
              child: Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      '${m.editedAt != null && !m.deleted ? 'edited · ' : ''}${fmtTime(m.createdAt)}',
                      style: TextStyle(fontSize: 10.5, color: mine ? Colors.white70 : muted(context)),
                    ),
                    ?ticks,
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
    return Padding(
      padding: EdgeInsets.only(top: cont ? 2 : 8),
      child: Row(
        mainAxisAlignment: mine ? MainAxisAlignment.end : MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (!mine) Opacity(opacity: cont ? 0 : 1, child: Avatar(m.sender, size: 26)),
          if (!mine) const SizedBox(width: 6),
          Flexible(child: bubble),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (loading) return const Center(child: CircularProgressIndicator());
    if (error != null) return EmptyState(Icons.error_outline, error!);
    final rows = _rows();
    return Column(
      children: [
        Expanded(
          child: messages.isEmpty
              ? const EmptyState(Icons.chat_bubble_outline, 'No messages yet. Say hello!')
              : ListView.builder(
                  controller: scroll,
                  reverse: true,
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
                  itemCount: rows.length + (allLoaded ? 0 : 1),
                  itemBuilder: (_, i) {
                    if (i == rows.length)
                      return const Padding(
                        padding: EdgeInsets.all(12),
                        child: Center(child: CircularProgressIndicator(strokeWidth: 2)),
                      );
                    final r = rows[rows.length - 1 - i];
                    return switch (r) {
                      _DayRow(:final label) => Center(
                        child: Padding(
                          padding: const EdgeInsets.symmetric(vertical: 8),
                          child: Text(
                            label,
                            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: muted(context)),
                          ),
                        ),
                      ),
                      _MsgRow(:final m, :final cont) => _bubble(m, cont),
                      _SeenRow(:final m) => _seenLine(m),
                    };
                  },
                ),
        ),
        SizedBox(
          height: 18,
          child: typing == null
              ? null
              : Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  child: Text(typing!, style: TextStyle(fontSize: 12, color: muted(context))),
                ),
        ),
        Material(
          color: Theme.of(context).colorScheme.surface,
          child: SafeArea(
            top: false,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(6, 6, 6, 6),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (uploads.isNotEmpty)
                    SizedBox(
                      height: 74,
                      child: ListView(
                        scrollDirection: Axis.horizontal,
                        children: [
                          for (final u in uploads)
                            Padding(
                              padding: const EdgeInsets.only(right: 6),
                              child: UploadChip(u, onRemove: () => setState(() => uploads.remove(u))),
                            ),
                        ],
                      ),
                    ),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [
                      IconButton(tooltip: 'Attach files (max 100 MB each)', icon: const Icon(Icons.attach_file), onPressed: _attach),
                      Expanded(
                        child: TextField(
                          controller: text,
                          minLines: 1,
                          maxLines: 5,
                          textCapitalization: TextCapitalization.sentences,
                          onChanged: _onTyping,
                          decoration: const InputDecoration(hintText: 'Write a message…', isDense: true),
                        ),
                      ),
                      const SizedBox(width: 4),
                      IconButton.filled(
                        tooltip: 'Send',
                        style: IconButton.styleFrom(backgroundColor: Brand.maroon, foregroundColor: Colors.white),
                        onPressed: sending ? null : _send,
                        icon: const Icon(Icons.send),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// Members of a group / main / task chat. Group admins rename, add and remove; anyone can leave a group.
class MembersScreen extends StatefulWidget {
  final String conversationId;
  const MembersScreen({super.key, required this.conversationId});
  @override
  State<MembersScreen> createState() => _MembersScreenState();
}

class _MembersScreenState extends State<MembersScreen> {
  ConversationDetail? d;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final r = await guard(context, () => api.get('/conversations/${widget.conversationId}'));
    if (r != null && mounted) setState(() => d = ConversationDetail.fromJson(r));
  }

  Future<void> _rename() async {
    final c = TextEditingController(text: d!.name);
    final name = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Group name'),
        content: TextField(controller: c, autofocus: true),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: const Text('Save')),
        ],
      ),
    );
    if (name != null && mounted && await guard(context, () => api.patch('/conversations/${d!.id}', {'name': name})) != null) _load();
  }

  Future<void> _add() async {
    final s = context.read<AppState>();
    final pool = s.activeUsers.where((u) => !d!.members.any((m) => m.user.id == u.id)).toList();
    final r = await pickUsers(context, title: 'Add members', users: pool);
    if (r == null || r.isEmpty || !mounted) return;
    if (await guard(context, () => api.post('/conversations/${d!.id}/members', {'user_ids': r})) != null) _load();
  }

  Future<void> _remove(Member m, {bool leave = false}) async {
    final ok = await confirm(
      context,
      leave ? 'Leave group?' : 'Remove member?',
      leave ? 'You will no longer see "${d!.name}".' : '${m.user.fullName} will be removed from "${d!.name}".',
      ok: leave ? 'Leave' : 'Remove',
      danger: true,
    );
    if (!ok || !mounted) return;
    if (await guard(context, () => api.del('/conversations/${d!.id}/members/${m.user.id}')) == null) return;
    if (!mounted) return;
    if (leave) {
      context.read<AppState>().loadConvsSoon();
      Navigator.of(context).popUntil((r) => r.isFirst);
    } else {
      _load();
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final c = d;
    final me = c?.members.where((m) => s.isMe(m.user.id)).firstOrNull;
    return Scaffold(
      appBar: AppBar(
        title: Text(c?.kind == 'group' ? 'Group members' : 'Members'),
        actions: [
          if (c != null && c.canManage) IconButton(tooltip: 'Rename group', icon: const Icon(Icons.edit_outlined), onPressed: _rename),
          if (c != null && c.canManage) IconButton(tooltip: 'Add members', icon: const Icon(Icons.person_add_alt), onPressed: _add),
        ],
      ),
      body: c == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(
              children: [
                if (c.kind == 'group')
                  ListTile(
                    title: Text(c.name, style: Theme.of(context).textTheme.titleMedium),
                    subtitle: Text('${c.members.length} members'),
                  ),
                for (final m in c.members)
                  ListTile(
                    leading: Avatar(m.user),
                    title: Text(m.user.fullName + (s.isMe(m.user.id) ? ' (you)' : '')),
                    subtitle: m.isAdmin && c.kind == 'group' ? const Text('Group admin') : null,
                    trailing: c.canManage && !s.isMe(m.user.id)
                        ? IconButton(
                            tooltip: 'Remove',
                            icon: const Icon(Icons.remove_circle_outline, color: Brand.overdue),
                            onPressed: () => _remove(m),
                          )
                        : null,
                  ),
                if (c.kind == 'group' && me != null)
                  Padding(
                    padding: const EdgeInsets.all(16),
                    child: OutlinedButton.icon(
                      style: OutlinedButton.styleFrom(foregroundColor: Brand.overdue),
                      onPressed: () => _remove(me, leave: true),
                      icon: const Icon(Icons.logout),
                      label: const Text('Leave group'),
                    ),
                  ),
              ],
            ),
    );
  }
}

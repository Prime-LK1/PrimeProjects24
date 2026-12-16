// A conversation: messages, files, typing, read receipts (✓ / ✓✓ / seen by), composer.
// ChatScreen wraps ChatView with a header; the task page embeds ChatView directly.
import 'dart:async';

import 'package:flutter/services.dart' show Clipboard, ClipboardData;

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import 'forward_screen.dart';
import '../widgets/mentions.dart';
import '../widgets/link_text.dart';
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
  Timer? _tick; // keeps "last seen 5 min ago" current

  @override
  void initState() {
    super.initState();
    _tick = Timer.periodic(const Duration(minutes: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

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
    final s = context.watch<AppState>(); // presence changes redraw the header
    final other = c?.kind == 'direct' && c?.otherUser != null ? s.userById(c!.otherUser!.id) : null;
    final online = (c?.members ?? []).where((m) => !s.isMe(m.user.id) && (s.userById(m.user.id)?.online ?? false)).length;
    final sub = c == null
        ? ''
        : switch (c.kind) {
            'direct' =>
              other?.online == true
                  ? 'Active now'
                  : other?.lastSeenAt != null
                  ? 'Last seen ${fmtLastSeen(other!.lastSeenAt!)}'
                  : 'Direct chat',
            'main' => 'Everyone · ${c.memberCount} members${online > 0 ? ' · $online online' : ''}',
            'task' => 'Task chat${online > 0 ? ' · $online online' : ''}',
            _ => '${c.memberCount} members${online > 0 ? ' · $online online' : ''}',
          };
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: Row(
          children: [
            if (c != null)
              c.kind == 'direct'
                  ? Stack(
                      children: [
                        ProfileTap(c.otherUser, child: Avatar(c.otherUser, size: 34)),
                        if (other?.online == true)
                          Positioned(
                            right: 0,
                            bottom: 0,
                            child: Container(
                              key: const Key('online-dot'),
                              width: 11,
                              height: 11,
                              decoration: BoxDecoration(
                                color: const Color(0xFF31A24C),
                                shape: BoxShape.circle,
                                border: Border.all(color: Theme.of(context).appBarTheme.backgroundColor ?? Brand.maroon, width: 2),
                              ),
                            ),
                          ),
                      ],
                    )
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
                  ProfileTap(
                    c?.kind == 'direct' ? c?.otherUser : null,
                    child: Text(c?.name ?? 'Chat', maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 17)),
                  ),
                  if (sub.isNotEmpty)
                    Text(
                      sub,
                      style: TextStyle(
                        fontSize: 12,
                        color: sub == 'Active now' ? const Color(0xFF9BE3AE) : Colors.white70,
                        fontWeight: sub == 'Active now' ? FontWeight.w600 : null,
                      ),
                    ),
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

  /// Who can be @mentioned (task page: assignees + viewers). Default: by chat type.
  final List<UserRef> Function()? mentionPool;
  const ChatView({super.key, required this.conversationId, this.onDetail, this.mentionPool});
  @override
  State<ChatView> createState() => _ChatViewState();
}

class _ChatViewState extends State<ChatView> {
  static const page = 50;
  ConversationDetail? d;
  List<Message> messages = [];
  bool loading = true, allLoaded = false, loadingOlder = false, sending = false;
  String? error, typing;
  String? reactBarFor; // message whose emoji bar is open
  Message? replyTo;
  String? flashId; // message highlighted after tapping a quote
  final _msgKeys = <String, GlobalKey>{};
  final mentions = MentionTracker();
  List<UserRef>? _taskPeople;

  /// Who can be mentioned: group/direct → members; main → everyone; task → assignees + viewers.
  List<UserRef> _mentionPool() {
    List<UserRef> list;
    if (widget.mentionPool != null) {
      list = widget.mentionPool!();
    } else if (d?.kind == 'main') {
      list = app.activeUsers.map((u) => u.ref).toList();
    } else if (d?.kind == 'task' && d?.taskId != null) {
      if (_taskPeople == null) {
        _taskPeople = [];
        api
            .get('/tasks/${d!.taskId}')
            .then((j) {
              final t = TaskDetail.fromJson(j);
              _taskPeople = [...t.assignees, ...t.watchers];
            })
            .catchError((_) {});
      }
      list = _taskPeople!;
    } else {
      list = (d?.members ?? []).map((m) => m.user).toList();
    }
    return list.where((u) => !app.isMe(u.id)).toList();
  }

  void _forward(Message m) {
    setState(() => reactBarFor = null);
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => ForwardScreen(message: m)));
  }

  void _jumpTo(String id) {
    final ctx = _msgKeys[id]?.currentContext;
    if (ctx == null) return toast(context, 'That message is further up — scroll up to load it');
    Scrollable.ensureVisible(ctx, duration: const Duration(milliseconds: 300), alignment: 0.5);
    setState(() => flashId = id);
    Future.delayed(const Duration(milliseconds: 1400), () {
      if (mounted && flashId == id) setState(() => flashId = null);
    });
  }

  String _quoteText(ReplyPreview q) {
    if (q.deleted) return 'Message deleted';
    final t = plainMentions(q.body);
    return t.isNotEmpty ? t : '📎 ${q.attachment ?? 'File'}';
  }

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
    final body = mentions.encode(text.text).trim();
    if (uploads.any((u) => u.done == null && !u.failed)) return toast(context, 'Please wait for the uploads to finish', error: true);
    final ids = uploads.where((u) => u.done != null).map((u) => u.done!.id).toList();
    if (body.isEmpty && ids.isEmpty) return;
    setState(() => sending = true);
    final r = await guard(
      context,
      () async => Message.fromJson(
        await api.post('/conversations/$id/messages', {'body': body, 'attachment_ids': ids, 'reply_to_id': replyTo?.id}),
      ),
    );
    if (!mounted) return;
    setState(() {
      sending = false;
      if (r != null) {
        text.clear();
        uploads.clear();
        replyTo = null;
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
    final preview = m.body.isNotEmpty ? plainMentions(m.body) : '📎 ${m.attachments.map((a) => a.fileName).join(', ')}';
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
                onTap: () => showProfileSheet(c, s.$1.id, s.$1.fullName),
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
                  onTap: () => showProfileSheet(c, u.id, u.fullName),
                ),
            ],
          ],
        ),
      ),
    );
  }

  Future<void> _messageMenu(Message m) async {
    final mine = app.isMe(m.sender?.id);
    if (m.deleted || m.isSystem) return;
    final current = _myReaction(m);
    final plain = plainMentions(m.body);
    final cs = Theme.of(context).colorScheme;
    setState(() => reactBarFor = null);
    final v = await showModalBottomSheet<String>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true, // size to the options (tall menus would otherwise be cut off)
      builder: (c) => SafeArea(
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              // reactions first, like the tap bar
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 6),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceEvenly,
                  children: [
                    for (final (e, label) in reactionEmojis)
                      Semantics(
                        label: label,
                        button: true,
                        child: InkWell(
                          key: Key('menu-react-$label'),
                          customBorder: const CircleBorder(),
                          onTap: () => Navigator.pop(c, 'react:$e'),
                          child: Container(
                            width: 54,
                            height: 54,
                            alignment: Alignment.center,
                            decoration: e == current
                                ? BoxDecoration(
                                    shape: BoxShape.circle,
                                    color: cs.primary.withValues(alpha: 0.12),
                                    border: Border.all(color: cs.primary, width: 2),
                                  )
                                : null,
                            child: Text(e, style: const TextStyle(fontSize: 30)),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              const Divider(height: 1),
              ListTile(leading: const Icon(Icons.reply), title: const Text('Reply'), onTap: () => Navigator.pop(c, 'reply')),
              ListTile(leading: const Icon(Icons.shortcut), title: const Text('Forward'), onTap: () => Navigator.pop(c, 'forward')),
              if (plain.isNotEmpty)
                ListTile(leading: const Icon(Icons.copy_outlined), title: const Text('Copy text'), onTap: () => Navigator.pop(c, 'copy')),
              if (mine)
                ListTile(
                  leading: const Icon(Icons.visibility_outlined),
                  title: const Text('Message info (seen by)'),
                  onTap: () => Navigator.pop(c, 'info'),
                ),
              if (mine && m.body.isNotEmpty)
                ListTile(leading: const Icon(Icons.edit_outlined), title: const Text('Edit'), onTap: () => Navigator.pop(c, 'edit')),
              if (mine || app.canManageUsers)
                ListTile(
                  leading: const Icon(Icons.delete_outline, color: Brand.overdue),
                  title: const Text('Delete', style: TextStyle(color: Brand.overdue)),
                  onTap: () => Navigator.pop(c, 'delete'),
                ),
            ],
          ),
        ),
      ),
    );
    if (!mounted || v == null) return;
    if (v.startsWith('react:')) return _react(m, v.substring(6));
    if (v == 'copy') {
      await Clipboard.setData(ClipboardData(text: plain));
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Copied')));
      return;
    }
    if (v == 'reply') return setState(() => replyTo = m);
    if (v == 'forward') return _forward(m);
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
    final tracker = MentionTracker();
    final c = TextEditingController(text: tracker.decode(m.body));
    final body = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Edit message'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(controller: c, autofocus: true, minLines: 1, maxLines: 6),
            const SizedBox(height: 6),
            MentionSuggestions(controller: c, tracker: tracker, pool: _mentionPool, maxHeight: 160),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, tracker.encode(c.text)), child: const Text('Save')),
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

  // ---------- reactions ----------
  String? _myReaction(Message m) => m.reactions.where((r) => app.isMe(r.user.id)).firstOrNull?.emoji;

  Future<void> _react(Message m, String emoji) async {
    setState(() => reactBarFor = null);
    final r = await guard(
      context,
      () => _myReaction(m) == emoji ? api.del('/messages/${m.id}/reaction') : api.put('/messages/${m.id}/reaction', {'emoji': emoji}),
    );
    if (r == null || !mounted) return;
    final updated = Message.fromJson(r);
    final i = messages.indexWhere((x) => x.id == m.id);
    if (i >= 0) setState(() => messages[i] = updated);
  }

  Widget _reactBar(Message m) {
    final mine = _myReaction(m);
    final cs = Theme.of(context).colorScheme;
    return Container(
      margin: const EdgeInsets.only(bottom: 4),
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(
        color: cs.surface,
        borderRadius: BorderRadius.circular(24),
        border: Border.all(color: Theme.of(context).dividerColor),
        boxShadow: const [BoxShadow(color: Color(0x22000000), blurRadius: 8, offset: Offset(0, 2))],
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final (e, label) in reactionEmojis)
            Semantics(
              label: label,
              button: true,
              child: InkWell(
                key: Key('react-$label'),
                customBorder: const CircleBorder(),
                onTap: () => _react(m, e),
                child: Container(
                  width: 42,
                  height: 42,
                  alignment: Alignment.center,
                  decoration: e == mine
                      ? BoxDecoration(
                          shape: BoxShape.circle,
                          border: Border.all(color: cs.primary, width: 2),
                        )
                      : null,
                  child: Text(e, style: const TextStyle(fontSize: 24)),
                ),
              ),
            ),
          Container(width: 1, height: 26, margin: const EdgeInsets.symmetric(horizontal: 3), color: Theme.of(context).dividerColor),
          IconButton(key: const Key('forward-button'), tooltip: 'Forward', icon: const Icon(Icons.shortcut), onPressed: () => _forward(m)),
          IconButton(
            key: const Key('reply-button'),
            tooltip: 'Reply',
            icon: const Icon(Icons.reply),
            onPressed: () => setState(() {
              reactBarFor = null;
              replyTo = m;
            }),
          ),
        ],
      ),
    );
  }

  Widget? _reactionChips(Message m) {
    if (m.reactions.isEmpty) return null;
    final mine = _myReaction(m);
    final cs = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: 2),
      child: Wrap(
        spacing: 4,
        runSpacing: 4,
        children: [
          for (final (e, label) in reactionEmojis)
            if (m.reactions.any((r) => r.emoji == e))
              GestureDetector(
                key: Key('chip-$label'),
                // tap my own → remove it; tap others' → see who reacted
                onTap: () => e == mine ? _react(m, e) : _whoReacted(m),
                onLongPress: () => _whoReacted(m),
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                  decoration: BoxDecoration(
                    color: e == mine ? surface3(context) : cs.surface,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: e == mine ? cs.primary : Theme.of(context).dividerColor),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(e, style: const TextStyle(fontSize: 15)),
                      if (m.reactions.where((r) => r.emoji == e).length > 1)
                        Padding(
                          padding: const EdgeInsets.only(left: 3),
                          child: Text('${m.reactions.where((r) => r.emoji == e).length}', style: const TextStyle(fontSize: 12)),
                        ),
                    ],
                  ),
                ),
              ),
        ],
      ),
    );
  }

  Future<void> _whoReacted(Message m) => showModalBottomSheet(
    context: context,
    showDragHandle: true,
    builder: (c) => SafeArea(
      child: ListView(
        shrinkWrap: true,
        children: [
          const Padding(
            padding: EdgeInsets.fromLTRB(16, 0, 16, 8),
            child: Text('Reactions', style: TextStyle(fontSize: 17, fontWeight: FontWeight.w600)),
          ),
          for (final r in m.reactions)
            ListTile(
              leading: Avatar(r.user, size: 34),
              title: Text(app.isMe(r.user.id) ? 'You' : r.user.fullName),
              subtitle: app.isMe(r.user.id) ? const Text('Tap to remove') : null,
              trailing: Text(r.emoji, style: const TextStyle(fontSize: 24)),
              onTap: app.isMe(r.user.id)
                  ? () {
                      Navigator.pop(c);
                      _react(m, r.emoji);
                    }
                  : () => showProfileSheet(c, r.user.id, r.user.fullName),
            ),
        ],
      ),
    ),
  );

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
      onTap: m.deleted ? null : () => setState(() => reactBarFor = reactBarFor == m.id ? null : m.id),
      child: Container(
        constraints: BoxConstraints(maxWidth: MediaQuery.of(context).size.width * 0.75),
        padding: const EdgeInsets.fromLTRB(12, 8, 12, 6),
        decoration: BoxDecoration(
          color: bg,
          borderRadius: BorderRadius.circular(14),
          border: flashId == m.id ? Border.all(color: Theme.of(context).colorScheme.primary, width: 3) : null,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            if (!mine && !cont && d?.kind != 'direct')
              ProfileTap(
                m.sender,
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 1),
                  child: Text(
                    m.sender?.fullName ?? '',
                    key: Key('sender-${m.id}'),
                    style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: dark ? const Color(0xFFD98080) : Brand.maroon),
                  ),
                ),
              ),
            if (m.forwarded && !m.deleted)
              Padding(
                padding: const EdgeInsets.only(bottom: 2),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(Icons.shortcut, size: 13, color: (fg ?? muted(context)).withValues(alpha: 0.75)),
                    const SizedBox(width: 3),
                    Text(
                      'Forwarded',
                      style: TextStyle(fontSize: 11.5, fontStyle: FontStyle.italic, color: (fg ?? muted(context)).withValues(alpha: 0.75)),
                    ),
                  ],
                ),
              ),
            if (m.replyTo != null && !m.deleted)
              GestureDetector(
                key: Key('quote-${m.id}'),
                onTap: () => _jumpTo(m.replyTo!.id),
                child: Container(
                  margin: const EdgeInsets.only(top: 2, bottom: 5),
                  padding: const EdgeInsets.fromLTRB(8, 4, 8, 4),
                  decoration: BoxDecoration(
                    color: (mine ? Colors.white : Colors.black).withValues(alpha: mine ? 0.15 : 0.05),
                    border: Border(left: BorderSide(color: mine ? Colors.white70 : Brand.maroon, width: 3)),
                    borderRadius: const BorderRadius.horizontal(right: Radius.circular(6)),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        m.replyTo!.sender == null ? '' : (app.isMe(m.replyTo!.sender!.id) ? 'You' : m.replyTo!.sender!.fullName),
                        style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: fg),
                      ),
                      Text(
                        _quoteText(m.replyTo!),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 13.5, color: fg?.withValues(alpha: 0.85) ?? muted(context)),
                      ),
                    ],
                  ),
                ),
              ),
            if (m.deleted)
              Text(
                'This message was deleted',
                style: TextStyle(fontStyle: FontStyle.italic, color: fg?.withValues(alpha: 0.8) ?? muted(context)),
              )
            else if (m.body.isNotEmpty)
              LinkText(
                m.body,
                style: TextStyle(color: fg, fontSize: 16.5, height: 1.35),
                mentionColor: mine ? Colors.white : null,
              ),
            if (!m.deleted)
              for (final a in m.attachments)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: a.isImage
                      ? GestureDetector(
                          onTap: () => openAttachment(context, a),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              AuthImage(a),
                              DownloadBar(a.id, onBrand: mine),
                            ],
                          ),
                        )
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
                      style: TextStyle(fontSize: 11, color: mine ? Colors.white70 : muted(context)),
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
      key: _msgKeys.putIfAbsent(m.id, GlobalKey.new),
      padding: EdgeInsets.only(top: cont ? 2 : 8),
      child: Row(
        mainAxisAlignment: mine ? MainAxisAlignment.end : MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (!mine)
            Opacity(
              opacity: cont ? 0 : 1,
              child: cont
                  ? Avatar(m.sender, size: 32)
                  : ProfileTap(m.sender, child: Avatar(m.sender, size: 32, key: Key('msg-avatar-${m.id}'))),
            ),
          if (!mine) const SizedBox(width: 6),
          Flexible(
            child: Column(
              crossAxisAlignment: mine ? CrossAxisAlignment.end : CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [if (reactBarFor == m.id && !m.deleted) _reactBar(m), bubble, if (!m.deleted) ?_reactionChips(m)],
            ),
          ),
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
                  if (replyTo != null)
                    Container(
                      margin: const EdgeInsets.only(bottom: 6),
                      padding: const EdgeInsets.fromLTRB(10, 4, 4, 4),
                      decoration: BoxDecoration(
                        color: surface3(context),
                        border: const Border(left: BorderSide(color: Brand.maroon, width: 3)),
                        borderRadius: const BorderRadius.horizontal(right: Radius.circular(8)),
                      ),
                      child: Row(
                        children: [
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  'Replying to ${app.isMe(replyTo!.sender?.id) ? 'yourself' : replyTo!.sender?.fullName ?? ''}',
                                  style: const TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600),
                                ),
                                Text(
                                  replyTo!.body.isNotEmpty
                                      ? plainMentions(replyTo!.body)
                                      : '📎 ${replyTo!.attachments.firstOrNull?.fileName ?? 'File'}',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(fontSize: 12.5, color: muted(context)),
                                ),
                              ],
                            ),
                          ),
                          IconButton(
                            tooltip: 'Cancel reply',
                            icon: const Icon(Icons.close, size: 18),
                            onPressed: () => setState(() => replyTo = null),
                          ),
                        ],
                      ),
                    ),
                  MentionSuggestions(controller: text, tracker: mentions, pool: _mentionPool),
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
                    onTap: () => showProfileSheet(context, m.user.id, m.user.fullName),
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

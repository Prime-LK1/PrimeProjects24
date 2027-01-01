// Task detail: status actions (overdue needs a reason), info, people, files,
// history, and the task chat.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../widgets/link_text.dart';
import '../api.dart';
import '../app_state.dart';
import '../live.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';
import '../widgets/mentions.dart' show ProfileTap;
import '../widgets/checklist.dart';
import '../widgets/file_widgets.dart';
import '../widgets/user_picker.dart';
import 'chat_view.dart';
import 'task_form.dart';

class TaskDetailScreen extends StatefulWidget {
  final String taskId;
  const TaskDetailScreen({super.key, required this.taskId});
  @override
  State<TaskDetailScreen> createState() => _TaskDetailScreenState();
}

class _TaskDetailScreenState extends State<TaskDetailScreen> with SingleTickerProviderStateMixin {
  TaskDetail? t;
  String? error;
  late final tabs = TabController(length: 2, vsync: this);
  StreamSubscription? _live;
  Timer? _debounce;
  final uploads = <UploadItem>[];

  @override
  void initState() {
    super.initState();
    _load();
    _live = live.events.listen((e) {
      if (e['type'] == 'task_updated' && e['task_id'] == widget.taskId) {
        _debounce?.cancel();
        _debounce = Timer(const Duration(milliseconds: 250), _load);
      }
    });
  }

  @override
  void dispose() {
    _live?.cancel();
    _debounce?.cancel();
    tabs.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final r = TaskDetail.fromJson(await api.get('/tasks/${widget.taskId}'));
      if (mounted) setState(() => t = r);
    } on ApiException catch (e) {
      if (!mounted) return;
      if (t != null && e.status == 404) {
        toast(context, 'This task is no longer available');
        Navigator.pop(context);
      } else {
        setState(() => error = e.message);
      }
    }
  }

  void _set(TaskDetail? r) {
    if (r != null && mounted) setState(() => t = r);
  }

  Future<void> _status(String status, {String? reason}) async {
    _set(
      await guard(
        context,
        () async => TaskDetail.fromJson(await api.post('/tasks/${t!.id}/status', {'status': status, 'reason': ?reason})),
      ),
    );
  }

  Future<void> _complete() async {
    final now = DateTime.now().millisecondsSinceEpoch;
    final overdue = t!.status == 'overdue' || t!.deadline < now;
    if (!overdue) {
      if (await confirm(
        context,
        'Mark as completed?',
        '"${t!.title}" will be marked Completed. Everyone involved is notified.',
        ok: 'Mark completed',
      )) {
        await _status('completed');
      }
      return;
    }
    final reason = TextEditingController();
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('Overdue task — reason required'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('The deadline was ${fmtDateTime(t!.deadline)}. A reason is required to complete an overdue task.'),
            const SizedBox(height: 12),
            TextField(
              controller: reason,
              autofocus: true,
              minLines: 2,
              maxLines: 5,
              decoration: const InputDecoration(labelText: 'Reason for the delay'),
            ),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: const Text('Cancel')),
          FilledButton(
            onPressed: () {
              if (reason.text.trim().length < 5) {
                toast(c, 'Please write a reason (at least 5 characters)', error: true);
                return;
              }
              Navigator.pop(c, true);
            },
            child: const Text('Complete task'),
          ),
        ],
      ),
    );
    if (ok == true && mounted) await _status('completed', reason: reason.text.trim());
  }

  Future<void> _edit() async {
    final r = await Navigator.push<TaskDetail>(context, MaterialPageRoute(builder: (_) => TaskFormScreen(task: t)));
    if (r != null) _load();
  }

  Future<void> _delete() async {
    final sure = await confirm(
      context,
      'Delete task?',
      '"${t!.title}" and its chat will be removed for everyone.',
      ok: 'Delete',
      danger: true,
    );
    if (!sure || !mounted) return;
    final ok = await guard(context, () => api.del('/tasks/${t!.id}'));
    if (ok != null && mounted) {
      toast(context, 'Task deleted');
      Navigator.pop(context);
    }
  }

  Future<void> _people(bool assignees) async {
    final s = context.read<AppState>();
    final pool = s.activeUsers.where((u) => assignees || !t!.assignees.any((a) => a.id == u.id)).toList();
    final current = (assignees ? t!.assignees : t!.watchers).map((u) => u.id).toList();
    final r = await pickUsers(context, title: assignees ? 'Assignees' : 'Viewers', users: pool, selected: current);
    if (r == null || !mounted) return;
    _set(
      await guard(
        context,
        () async => TaskDetail.fromJson(await api.put('/tasks/${t!.id}/${assignees ? 'assignees' : 'watchers'}', {'user_ids': r})),
      ),
    );
  }

  Future<void> _attach() async {
    final files = await chooseFiles(context);
    if (files.isEmpty || !mounted) return;
    final ids = <String>[];
    for (final f in files) {
      final u = UploadItem(f);
      setState(() => uploads.add(u));
      try {
        final a = await api.upload(f.name, f.length, f.open, onProgress: (p) => setState(() => u.progress = p));
        ids.add(a.id);
      } catch (e) {
        if (mounted) toastError(context, e);
      }
      if (mounted) setState(() => uploads.remove(u));
    }
    if (ids.isEmpty || !mounted) return;
    _set(await guard(context, () async => TaskDetail.fromJson(await api.post('/tasks/${t!.id}/attachments', {'attachment_ids': ids}))));
    if (mounted) toast(context, ids.length == 1 ? 'File attached' : '${ids.length} files attached');
  }

  /// Ticks / unticks a checklist item: shown at once, then saved.
  Future<void> _tick(ChecklistItem item, bool done) async {
    final task = t!;
    final me = context.read<AppState>().user;
    final i = task.checklist.indexWhere((x) => x.id == item.id);
    if (i < 0) return;
    setState(
      () => task.checklist[i] = ChecklistItem(
        item.id,
        item.text,
        done: done,
        doneBy: done ? me?.ref : null,
        doneAt: done ? DateTime.now().millisecondsSinceEpoch : null,
      ),
    );
    await guard(context, () => api.post('/tasks/${task.id}/checklist/${item.id}', {'done': done}));
    // the server's version, once the tapping stops
    _debounce?.cancel();
    if (mounted) _debounce = Timer(const Duration(milliseconds: 250), _load);
  }

  Future<void> _removeFile(Attachment a) async {
    if (!await confirm(context, 'Remove file?', '"${a.fileName}" will be deleted from the server.', ok: 'Remove', danger: true)) return;
    if (!mounted) return;
    _set(await guard(context, () async => TaskDetail.fromJson(await api.del('/tasks/${t!.id}/attachments/${a.id}'))));
  }

  @override
  Widget build(BuildContext context) {
    final task = t;
    return Scaffold(
      appBar: AppBar(
        title: Text(task?.title ?? 'Task', maxLines: 1, overflow: TextOverflow.ellipsis),
        actions: [
          if (task != null && (task.canEdit || task.canDelete))
            PopupMenuButton<String>(
              onSelected: (v) => v == 'edit' ? _edit() : _delete(),
              itemBuilder: (_) => [
                if (task.canEdit) const PopupMenuItem(value: 'edit', child: Text('Edit task')),
                if (task.canDelete) const PopupMenuItem(value: 'delete', child: Text('Delete task')),
              ],
            ),
        ],
        bottom: TabBar(
          controller: tabs,
          labelColor: Colors.white,
          unselectedLabelColor: Colors.white70,
          indicatorColor: Colors.white,
          tabs: const [
            Tab(text: 'Details'),
            Tab(text: 'Chat'),
          ],
        ),
      ),
      body: task == null
          ? (error != null ? EmptyState(Icons.error_outline, error!) : const Center(child: CircularProgressIndicator()))
          : TabBarView(
              controller: tabs,
              children: [
                RefreshIndicator(onRefresh: _load, child: _details(task)),
                ChatView(conversationId: task.conversationId, mentionPool: () => [...task.assignees, ...task.watchers]),
              ],
            ),
    );
  }

  Widget _details(TaskDetail t) {
    final s = context.read<AppState>();
    final now = DateTime.now().millisecondsSinceEpoch;
    final late = t.status != 'completed' && t.deadline < now;
    final actions = <Widget>[
      if (t.canChangeStatus && t.status == 'pending') FilledButton(onPressed: () => _status('ongoing'), child: const Text('Start task')),
      if (t.canChangeStatus && t.status != 'completed')
        t.status == 'pending'
            ? OutlinedButton(onPressed: _complete, child: const Text('Mark completed'))
            : FilledButton(onPressed: _complete, child: const Text('Mark completed')),
      if (t.canChangeStatus && t.status == 'ongoing' && t.deadline > now)
        OutlinedButton(onPressed: () => _status('pending'), child: const Text('Back to pending')),
      if (t.canChangeStatus && t.status == 'completed' && t.canEdit)
        OutlinedButton(onPressed: () => _status('ongoing'), child: const Text('Reopen')),
    ];
    Widget meta(String k, Widget v) => Padding(
      padding: const EdgeInsets.symmetric(vertical: 5),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          SizedBox(
            width: 110,
            child: Text(k, style: TextStyle(color: muted(context), fontSize: 13)),
          ),
          Expanded(child: v),
        ],
      ),
    );
    final canAttach = t.canChangeStatus || t.canEdit;
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Wrap(
          spacing: 8,
          runSpacing: 8,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [StatusBadge(t.status), PriorityTag(t.priority)],
        ),
        if (actions.isNotEmpty) ...[const SizedBox(height: 12), Wrap(spacing: 8, runSpacing: 8, children: actions)],
        const SizedBox(height: 16),
        meta(
          'Deadline',
          Text(
            '${fmtDateTime(t.deadline)}  (${fmtRelative(t.deadline)})',
            style: TextStyle(color: late ? Brand.overdue : null, fontWeight: late ? FontWeight.w600 : null),
          ),
        ),
        meta('Created by', Align(alignment: Alignment.centerLeft, child: PersonChip(t.createdBy))),
        meta('Created', Text(fmtDateTime(t.createdAt), style: const TextStyle(fontSize: 13))),
        if (t.completedBy != null)
          meta(
            'Completed by',
            Align(
              alignment: Alignment.centerLeft,
              child: Wrap(
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 6,
                children: [
                  PersonChip(t.completedBy!),
                  Text(fmtDateTime(t.completedAt ?? 0), style: const TextStyle(fontSize: 12.5)),
                ],
              ),
            ),
          ),
        if (t.overdueReason != null) ...[
          const SizedBox(height: 10),
          Container(
            padding: const EdgeInsets.all(10),
            decoration: BoxDecoration(
              color: surface3(context),
              border: const Border(left: BorderSide(color: Brand.overdue, width: 3)),
              borderRadius: const BorderRadius.horizontal(right: Radius.circular(6)),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [const SectionTitle('Reason for overdue completion'), Text(t.overdueReason!)],
            ),
          ),
        ],
        if (t.description.isNotEmpty) ...[
          const SizedBox(height: 16),
          const SectionTitle('Description'),
          LinkText(t.description, selectable: true, linkColor: Theme.of(context).colorScheme.primary),
        ],
        if (t.checklist.isNotEmpty) ...[
          const SizedBox(height: 16),
          SectionTitle('Checklist (${t.checklist.where((i) => i.done).length}/${t.checklist.length})'),
          ChecklistView(t.checklist, onTick: _tick),
        ],
        const SizedBox(height: 16),
        SectionTitle('Assignees', trailing: t.canEdit ? _linkButton('Change', () => _people(true)) : null),
        Wrap(spacing: 6, runSpacing: 6, children: [for (final u in t.assignees) PersonChip(u)]),
        const SizedBox(height: 16),
        SectionTitle('Viewers', trailing: t.canEdit ? _linkButton('Change', () => _people(false)) : null),
        t.watchers.isEmpty
            ? Text(
                'No viewers. Viewers can follow the task, chat and get status updates.',
                style: TextStyle(color: muted(context), fontSize: 13),
              )
            : Wrap(spacing: 6, runSpacing: 6, children: [for (final u in t.watchers) PersonChip(u)]),
        const SizedBox(height: 16),
        SectionTitle(
          'Files (${t.attachments.where((a) => !a.expired).length})',
          trailing: canAttach ? _linkButton('Attach files', _attach) : null,
        ),
        for (final u in uploads)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: UploadChip(u, onRemove: () {}),
          ),
        if (t.attachments.isEmpty && uploads.isEmpty) Text('No files yet.', style: TextStyle(color: muted(context), fontSize: 13)),
        for (final a in t.attachments)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: FileTile(
              a,
              showUploader: true,
              onRemove: !a.expired && (t.canEdit || s.isMe(a.uploader.id)) ? () => _removeFile(a) : null,
            ),
          ),
        const SizedBox(height: 16),
        const SectionTitle('History'),
        for (final h in t.history.reversed)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Container(
                  margin: const EdgeInsets.only(top: 5, right: 10),
                  width: 9,
                  height: 9,
                  decoration: BoxDecoration(color: Brand.status(h.toStatus), shape: BoxShape.circle),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text.rich(
                        TextSpan(
                          children: [
                            TextSpan(text: h.fromStatus != null ? '${statusLabel[h.fromStatus]} → ' : 'Created as '),
                            TextSpan(
                              text: statusLabel[h.toStatus],
                              style: const TextStyle(fontWeight: FontWeight.w700),
                            ),
                          ],
                        ),
                      ),
                      ProfileTap(
                        h.changedBy,
                        child: Text(
                          '${h.changedBy?.fullName ?? 'System (deadline passed)'} · ${fmtDateTime(h.createdAt)}',
                          style: TextStyle(fontSize: 12, color: muted(context)),
                        ),
                      ),
                      if (h.reason != null) Text('“${h.reason}”', style: const TextStyle(fontSize: 12.5)),
                    ],
                  ),
                ),
              ],
            ),
          ),
        const SizedBox(height: 40),
      ],
    );
  }

  Widget _linkButton(String label, VoidCallback onTap) => InkWell(
    onTap: onTap,
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
      child: Text(
        label,
        style: TextStyle(color: Theme.of(context).colorScheme.primary, fontWeight: FontWeight.w600, fontSize: 13),
      ),
    ),
  );
}

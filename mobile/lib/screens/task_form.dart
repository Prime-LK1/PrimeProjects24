// New task / edit task.
import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../widgets/mentions.dart';
import '../api.dart';
import '../app_state.dart';
import '../models.dart';
import '../util.dart';
import '../widgets/checklist.dart';
import '../widgets/file_widgets.dart';
import '../widgets/user_picker.dart';

class TaskFormScreen extends StatefulWidget {
  final TaskDetail? task; // null = new task
  const TaskFormScreen({super.key, this.task});
  @override
  State<TaskFormScreen> createState() => _TaskFormScreenState();
}

class _TaskFormScreenState extends State<TaskFormScreen> {
  late final title = TextEditingController(text: widget.task?.title);
  final descMentions = MentionTracker();
  late final desc = TextEditingController(text: descMentions.decode(widget.task?.description ?? ''));
  late String priority = widget.task?.priority ?? 'normal';
  late DateTime deadline;
  List<String> assignees = [], watchers = [];
  late final checklist = ChecklistController(widget.task?.checklist ?? []);
  final uploads = <UploadItem>[]; // new task only; the task page has its own "Attach files"
  bool busy = false;

  @override
  void initState() {
    super.initState();
    if (widget.task != null) {
      deadline = DateTime.fromMillisecondsSinceEpoch(widget.task!.deadline);
    } else {
      final t = DateTime.now().add(const Duration(days: 1));
      deadline = DateTime(t.year, t.month, t.day, 17);
    }
  }

  @override
  void dispose() {
    checklist.dispose();
    title.dispose();
    desc.dispose();
    super.dispose();
  }

  Future<void> _attach() async {
    for (final f in await chooseFiles(context)) {
      final u = UploadItem(f);
      if (!mounted) return;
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
            if (!mounted) return;
            setState(() => u.failed = true);
            toastError(context, e);
          });
    }
  }

  Future<void> _pickDeadline() async {
    final d = await showDatePicker(
      context: context,
      initialDate: deadline,
      firstDate: DateTime.now().subtract(const Duration(days: 1)),
      lastDate: DateTime(2100),
    );
    if (d == null || !mounted) return;
    final t = await showTimePicker(context: context, initialTime: TimeOfDay.fromDateTime(deadline));
    if (t == null) return;
    setState(() => deadline = DateTime(d.year, d.month, d.day, t.hour, t.minute));
  }

  Future<void> _save() async {
    final ms = deadline.millisecondsSinceEpoch;
    if (title.text.trim().isEmpty) return toast(context, 'Please enter a title', error: true);
    if (uploads.any((u) => u.done == null && !u.failed)) return toast(context, 'Please wait for the uploads to finish', error: true);
    final failed = uploads.where((u) => u.failed).firstOrNull;
    if (failed != null) {
      return toast(context, '"${failed.file.name}" didn\'t upload. Remove it, or attach it again.', error: true);
    }
    final items = checklist.value;
    setState(() => busy = true);
    final result = await guard(context, () async {
      if (widget.task == null) {
        if (assignees.isEmpty) throw 'Assign the task to at least one person';
        if (ms <= DateTime.now().millisecondsSinceEpoch) throw 'The deadline must be in the future';
        return TaskDetail.fromJson(
          await api.post('/tasks', {
            'title': title.text.trim(),
            'description': descMentions.encode(desc.text),
            'priority': priority,
            'deadline': ms,
            'assignee_ids': assignees,
            'watcher_ids': watchers,
            'checklist': [for (final (_, text) in items) text],
            'attachment_ids': [for (final u in uploads) u.done!.id],
          }),
        );
      }
      final t = widget.task!;
      final changes = <String, dynamic>{
        if (title.text.trim() != t.title) 'title': title.text.trim(),
        if (descMentions.encode(desc.text) != t.description) 'description': descMentions.encode(desc.text),
        if (priority != t.priority) 'priority': priority,
        if (ms != t.deadline) 'deadline': ms,
        if (!listEquals(items, [for (final i in t.checklist) (i.id, i.text)]))
          'checklist': [
            for (final (id, text) in items) {'id': id, 'text': text},
          ],
      };
      return changes.isEmpty ? t : TaskDetail.fromJson(await api.patch('/tasks/${t.id}', changes));
    });
    if (mounted) setState(() => busy = false);
    if (result != null && mounted) Navigator.pop(context, result);
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final users = s.activeUsers;
    final isNew = widget.task == null;
    return Scaffold(
      appBar: AppBar(title: Text(isNew ? 'New task' : 'Edit task')),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          TextField(
            controller: title,
            maxLength: 200,
            decoration: const InputDecoration(labelText: 'Title', counterText: ''),
          ),
          const SizedBox(height: 12),
          TextField(
            controller: desc,
            minLines: 3,
            maxLines: 8,
            decoration: const InputDecoration(labelText: 'Description', hintText: 'Type @ to mention an assignee or viewer'),
          ),
          MentionSuggestions(
            controller: desc,
            tracker: descMentions,
            // only the task's assignees and viewers can be mentioned
            pool: () {
              final t = widget.task;
              final people = t != null
                  ? [...t.assignees, ...t.watchers]
                  : [
                      ...assignees,
                      ...watchers,
                    ].map((id) => s.users.where((u) => u.id == id).firstOrNull?.ref).whereType<UserRef>().toList();
              return people.where((u) => !s.isMe(u.id)).toList();
            },
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              Expanded(
                child: InkWell(
                  onTap: _pickDeadline,
                  child: InputDecorator(
                    decoration: const InputDecoration(labelText: 'Deadline', suffixIcon: Icon(Icons.event)),
                    child: Text(fmtDateTime(deadline.millisecondsSinceEpoch)),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              SizedBox(
                width: 130,
                child: DropdownButtonFormField<String>(
                  initialValue: priority,
                  decoration: const InputDecoration(labelText: 'Priority'),
                  items: [for (final e in priorityLabel.entries) DropdownMenuItem(value: e.key, child: Text(e.value))],
                  onChanged: (v) => setState(() => priority = v ?? 'normal'),
                ),
              ),
            ],
          ),
          if (isNew) ...[
            const SizedBox(height: 16),
            PeopleField(label: 'Assign to (one or more)', pool: users, value: assignees, onChanged: (v) => setState(() => assignees = v)),
            const SizedBox(height: 12),
            PeopleField(
              label: 'Viewers',
              pool: users,
              value: watchers,
              onChanged: (v) => setState(() => watchers = v),
              help: 'Optional — people who can follow the task, chat and get status updates',
            ),
          ],
          const SizedBox(height: 16),
          const SectionTitle('Checklist'),
          Text('Optional — everyone on the task can tick items off', style: TextStyle(fontSize: 12.5, color: muted(context))),
          const SizedBox(height: 8),
          ChecklistEditor(checklist),
          if (isNew) ...[
            const SizedBox(height: 12),
            const SectionTitle('Files'),
            if (uploads.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [for (final u in uploads) UploadChip(u, onRemove: () => setState(() => uploads.remove(u)))],
                ),
              ),
            TextButton.icon(onPressed: _attach, icon: const Icon(Icons.attach_file, size: 18), label: const Text('Attach files')),
          ],
          const SizedBox(height: 24),
          FilledButton(
            onPressed: busy ? null : _save,
            child: Text(
              busy
                  ? 'Saving…'
                  : isNew
                  ? 'Create task'
                  : 'Save',
            ),
          ),
        ],
      ),
    );
  }
}

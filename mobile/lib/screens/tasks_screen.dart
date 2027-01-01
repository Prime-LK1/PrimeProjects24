// Tasks tab: scopes (Mine / Assigned / Viewing / Created / All), status filter, search.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../live.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';
import '../widgets/mentions.dart' show ProfileTap;
import 'task_detail_screen.dart';
import 'reports_screen.dart';
import 'task_form.dart';

class TasksScreen extends StatefulWidget {
  const TasksScreen({super.key});
  @override
  State<TasksScreen> createState() => _TasksScreenState();
}

class _TasksScreenState extends State<TasksScreen> {
  String scope = 'mine';
  String? status;
  String q = '';
  List<TaskSummary>? tasks;
  String? error;
  StreamSubscription? _live;
  Timer? _debounce;

  @override
  void initState() {
    super.initState();
    _load();
    _live = live.events.listen((e) {
      if (e['type'] == 'task_updated') {
        _debounce?.cancel();
        _debounce = Timer(const Duration(milliseconds: 400), _load);
      }
    });
  }

  @override
  void dispose() {
    _live?.cancel();
    _debounce?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    final params = {'scope': scope, 'status': ?status, if (q.isNotEmpty) 'q': q};
    try {
      final r = await api.get('/tasks?${Uri(queryParameters: params).query}') as List;
      if (mounted) {
        setState(() {
          tasks = r.map((e) => TaskSummary.fromJson(e)).toList();
          error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    }
  }

  Future<void> _newTask() async {
    final created = await Navigator.push<TaskDetail>(context, MaterialPageRoute(builder: (_) => const TaskFormScreen()));
    if (created != null && mounted) {
      toast(context, 'Task created — assignees have been notified');
      _load();
      Navigator.push(context, MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: created.id)));
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final scopes = {'mine': 'Mine', 'assigned': 'Assigned', 'watching': 'Viewing', 'created': 'Created', if (s.seesAllTasks) 'all': 'All'};
    return Scaffold(
      appBar: AppBar(
        title: const Text('Tasks'),
        actions: [
          if (s.canRunReports)
            IconButton(
              tooltip: 'Reports',
              icon: const Icon(Icons.bar_chart),
              onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const ReportsScreen())),
            ),
        ],
      ),
      floatingActionButton: s.canCreateTasks
          ? FloatingActionButton.extended(
              heroTag: 'fab-tasks',
              onPressed: _newTask,
              icon: const Icon(Icons.add),
              label: const Text('New task'),
            )
          : null,
      body: Column(
        children: [
          Material(
            color: Theme.of(context).colorScheme.surface,
            child: Column(
              children: [
                SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.fromLTRB(12, 10, 12, 0),
                  child: Row(
                    children: [
                      for (final e in scopes.entries)
                        Padding(
                          padding: const EdgeInsets.only(right: 6),
                          child: ChoiceChip(
                            label: Text(e.value),
                            selected: scope == e.key,
                            labelStyle: TextStyle(color: scope == e.key ? Colors.white : null),
                            onSelected: (_) {
                              setState(() => scope = e.key);
                              _load();
                            },
                          ),
                        ),
                    ],
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                  child: TextField(
                    decoration: const InputDecoration(prefixIcon: Icon(Icons.search), hintText: 'Search tasks…', isDense: true),
                    onChanged: (v) {
                      q = v.trim();
                      _debounce?.cancel();
                      _debounce = Timer(const Duration(milliseconds: 300), _load);
                    },
                  ),
                ),
                SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                  child: Row(
                    children: [
                      for (final st in [null, 'pending', 'ongoing', 'overdue', 'completed'])
                        Padding(
                          padding: const EdgeInsets.only(right: 6),
                          child: FilterChip(
                            label: Text(st == null ? 'All' : statusLabel[st]!),
                            selected: status == st,
                            showCheckmark: false,
                            labelStyle: TextStyle(color: status == st ? Colors.white : null, fontSize: 12.5),
                            onSelected: (_) {
                              setState(() => status = st);
                              _load();
                            },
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
              onRefresh: _load,
              child: tasks == null
                  ? (error != null
                        ? ListView(children: [EmptyState(Icons.cloud_off, error!)])
                        : const Center(child: CircularProgressIndicator()))
                  : tasks!.isEmpty
                  ? ListView(
                      children: [
                        EmptyState(Icons.task_alt, status != null || q.isNotEmpty ? 'No tasks match these filters.' : 'No tasks here yet.'),
                      ],
                    )
                  : ListView.separated(
                      padding: const EdgeInsets.only(bottom: 90),
                      itemCount: tasks!.length,
                      separatorBuilder: (_, _) => const Divider(height: 1),
                      itemBuilder: (_, i) => _TaskTile(
                        tasks![i],
                        onTap: () async {
                          await Navigator.push(context, MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: tasks![i].id)));
                          _load();
                        },
                      ),
                    ),
            ),
          ),
        ],
      ),
    );
  }
}

class _TaskTile extends StatelessWidget {
  final TaskSummary t;
  final VoidCallback onTap;
  const _TaskTile(this.t, {required this.onTap});
  @override
  Widget build(BuildContext context) {
    final late = t.status != 'completed' && t.deadline < DateTime.now().millisecondsSinceEpoch;
    return InkWell(
      onTap: onTap,
      child: Container(
        color: Theme.of(context).colorScheme.surface,
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    t.title,
                    style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 15),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const SizedBox(width: 8),
                StatusBadge(t.status),
              ],
            ),
            const SizedBox(height: 6),
            Row(
              children: [
                PriorityTag(t.priority),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(
                    t.status == 'completed' && t.completedAt != null
                        ? 'Completed ${fmtRelative(t.completedAt!)}'
                        : '${late ? 'Was due' : 'Due'} ${fmtRelative(t.deadline)}',
                    style: TextStyle(
                      fontSize: 12,
                      color: late ? const Color(0xFFB33A3A) : muted(context),
                      fontWeight: late ? FontWeight.w600 : null,
                    ),
                  ),
                ),
                if (t.checklistTotal > 0) ...[
                  Icon(Icons.check_box_outlined, size: 15, color: t.checklistDone == t.checklistTotal ? Brand.completed : muted(context)),
                  const SizedBox(width: 2),
                  Text(
                    '${t.checklistDone}/${t.checklistTotal}',
                    style: TextStyle(fontSize: 12, color: t.checklistDone == t.checklistTotal ? Brand.completed : muted(context)),
                  ),
                  const SizedBox(width: 6),
                ],
                for (final u in t.assignees.take(3))
                  Padding(
                    padding: const EdgeInsets.only(left: 2),
                    child: ProfileTap(u, child: Avatar(u, size: 24)),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

// Task reports: filters, summary, per-person breakdown, tasks with delay reasons.
// Export to Excel or CSV (opened / shared from the phone).
import 'package:material_ui/material_ui.dart';
import 'package:open_filex/open_filex.dart';
import 'package:provider/provider.dart';
import 'package:share_plus/share_plus.dart';

import '../api.dart';
import '../app_state.dart';
import '../theme.dart';
import '../util.dart';
import 'task_detail_screen.dart';

class ReportsScreen extends StatefulWidget {
  const ReportsScreen({super.key});
  @override
  State<ReportsScreen> createState() => _ReportsScreenState();
}

class _ReportsScreenState extends State<ReportsScreen> {
  late DateTimeRange range;
  String? userId, creatorId, status;
  bool overdueOnly = false, loading = false;
  Map<String, dynamic>? r;
  String? error;

  @override
  void initState() {
    super.initState();
    final now = DateTime.now();
    range = DateTimeRange(start: DateTime(now.year, now.month, 1), end: DateTime(now.year, now.month + 1, 0));
    _run();
  }

  Map<String, String> _query() => {
    'from': '${DateTime(range.start.year, range.start.month, range.start.day).millisecondsSinceEpoch}',
    'to': '${DateTime(range.end.year, range.end.month, range.end.day, 23, 59, 59).millisecondsSinceEpoch}',
    'user_id': ?userId,
    'creator_id': ?creatorId,
    'status': ?status,
    if (overdueOnly) 'overdue_only': 'true',
  };

  Future<void> _run() async {
    setState(() {
      loading = true;
      error = null;
    });
    try {
      final res = await api.get('/reports/tasks?${Uri(queryParameters: _query()).query}');
      if (mounted) setState(() => r = Map<String, dynamic>.from(res));
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  Future<void> _export(String format, {bool share = false}) async {
    final q = {..._query(), 'format': format};
    final name = 'PrimeProjects24-task-report-${DateTime.now().toIso8601String().substring(0, 10)}.$format';
    toast(context, 'Preparing $name…');
    final path = await guard(context, () => api.downloadPath('/reports/tasks?${Uri(queryParameters: q).query}', name));
    if (path == null || !mounted) return;
    if (share) {
      await SharePlus.instance.share(ShareParams(files: [XFile(path)]));
    } else {
      final o = await OpenFilex.open(path);
      if (o.type != ResultType.done && mounted) toast(context, 'Saved to $path');
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final users = s.activeUsers;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Reports'),
        actions: [
          PopupMenuButton<String>(
            icon: const Icon(Icons.ios_share),
            tooltip: 'Export',
            onSelected: (v) => _export(v.split(':').first, share: v.endsWith(':share')),
            itemBuilder: (_) => const [
              PopupMenuItem(value: 'xlsx', child: Text('Open in Excel')),
              PopupMenuItem(value: 'xlsx:share', child: Text('Share Excel file…')),
              PopupMenuItem(value: 'csv:share', child: Text('Share CSV file…')),
            ],
          ),
        ],
      ),
      body: RefreshIndicator(
        onRefresh: _run,
        child: ListView(
          padding: const EdgeInsets.all(12),
          children: [
            Card(
              child: ExpansionTile(
                title: const Text('Filters'),
                subtitle: Text('${fmtShortDate(range.start)} – ${fmtShortDate(range.end)}${overdueOnly ? ' · overdue only' : ''}'),
                childrenPadding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                children: [
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: const Icon(Icons.date_range),
                    title: const Text('Deadline between'),
                    subtitle: Text('${fmtShortDate(range.start)} – ${fmtShortDate(range.end)}'),
                    onTap: () async {
                      final x = await showDateRangePicker(
                        context: context,
                        firstDate: DateTime(2020),
                        lastDate: DateTime(2100),
                        initialDateRange: range,
                      );
                      if (x != null) setState(() => range = x);
                    },
                  ),
                  _drop('Assigned to', userId, {for (final u in users) u.id: u.fullName}, (v) => setState(() => userId = v)),
                  const SizedBox(height: 10),
                  _drop('Created by', creatorId, {for (final u in users) u.id: u.fullName}, (v) => setState(() => creatorId = v)),
                  const SizedBox(height: 10),
                  _drop('Status', status, statusLabel, (v) => setState(() => status = v)),
                  SwitchListTile(
                    contentPadding: EdgeInsets.zero,
                    title: const Text('Only overdue / completed late'),
                    value: overdueOnly,
                    onChanged: (v) => setState(() => overdueOnly = v),
                  ),
                  SizedBox(
                    width: double.infinity,
                    child: FilledButton(onPressed: loading ? null : _run, child: const Text('Run report')),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 12),
            if (loading && r == null)
              const Center(
                child: Padding(padding: EdgeInsets.all(30), child: CircularProgressIndicator()),
              ),
            if (error != null) EmptyState(Icons.error_outline, error!),
            if (r != null) ..._results(r!),
          ],
        ),
      ),
    );
  }

  Widget _drop(String label, String? value, Map<String, String> items, ValueChanged<String?> onChanged) => DropdownButtonFormField<String?>(
    initialValue: value,
    isExpanded: true,
    decoration: InputDecoration(labelText: label, isDense: true),
    items: [
      const DropdownMenuItem<String?>(value: null, child: Text('Any')),
      for (final e in items.entries)
        DropdownMenuItem<String?>(
          value: e.key,
          child: Text(e.value, overflow: TextOverflow.ellipsis),
        ),
    ],
    onChanged: onChanged,
  );

  List<Widget> _results(Map<String, dynamic> r) {
    final s = Map<String, dynamic>.from(r['summary']);
    final people = (r['people'] as List).cast<Map>();
    final tasks = (r['tasks'] as List).cast<Map>();
    num n(String k) => s[k] as num;
    final avg = n('avg_completion_hours');
    Widget tile(String label, String value, [String? sub]) => Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        border: Border.all(color: Theme.of(context).dividerColor),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            value,
            style: TextStyle(fontSize: 22, fontWeight: FontWeight.w700, color: Theme.of(context).colorScheme.primary),
          ),
          Text(label, style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 12.5)),
          if (sub != null) Text(sub, style: TextStyle(fontSize: 11.5, color: muted(context))),
        ],
      ),
    );
    String late(Map t) {
      final d = t['days_late'] as num?;
      return d == null
          ? ''
          : d < 1
          ? ' <1d'
          : ' ${d}d';
    }

    return [
      Text('${r['scope']} · ${fmtDateTime((r['generated_at'] as num).toInt())}', style: TextStyle(fontSize: 12, color: muted(context))),
      const SizedBox(height: 10),
      GridView(
        shrinkWrap: true,
        physics: const NeverScrollableScrollPhysics(),
        gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: 2,
          mainAxisSpacing: 8,
          crossAxisSpacing: 8,
          mainAxisExtent: 104,
        ),
        children: [
          tile('Tasks', '${n('total')}'),
          tile('Completed', '${n('completed')}', '${n('completion_rate')}% of tasks'),
          tile('On time', '${n('completed_on_time')}', '${n('on_time_rate')}% of completed'),
          tile('Completed late', '${n('completed_late')}'),
          tile('Overdue now', '${n('overdue')}'),
          tile('Avg. time to complete', avg >= 48 ? '${(avg / 24).toStringAsFixed(1)} d' : '$avg h'),
        ],
      ),
      const SizedBox(height: 16),
      const SectionTitle('People'),
      if (people.isEmpty) Text('No assigned tasks in this report.', style: TextStyle(color: muted(context))),
      for (final p in people)
        Card(
          margin: const EdgeInsets.only(bottom: 6),
          child: ListTile(
            title: Text('${p['name']}'),
            subtitle: Text(
              '${p['assigned']} assigned · ${p['completed']} completed (${p['on_time']} on time, ${p['late']} late) · ${p['open']} open',
            ),
            trailing: (p['overdue_open'] as num) > 0
                ? Text(
                    '${p['overdue_open']} overdue',
                    style: const TextStyle(color: Brand.overdue, fontWeight: FontWeight.w600),
                  )
                : null,
          ),
        ),
      const SizedBox(height: 16),
      SectionTitle('Tasks (${tasks.length})'),
      if (tasks.isEmpty) Text('No tasks match these filters.', style: TextStyle(color: muted(context))),
      for (final t in tasks)
        Card(
          margin: const EdgeInsets.only(bottom: 6),
          child: ListTile(
            onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => TaskDetailScreen(taskId: t['id']))),
            title: Row(
              children: [
                Expanded(
                  child: Text('${t['title']}', style: const TextStyle(fontWeight: FontWeight.w600)),
                ),
                StatusBadge('${t['status']}'),
              ],
            ),
            subtitle: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const SizedBox(height: 4),
                Text(
                  '${(t['assignees'] as List).join(', ')} · due ${fmtDateTime((t['deadline'] as num).toInt())}',
                  style: const TextStyle(fontSize: 12.5),
                ),
                if (t['status'] == 'completed')
                  Text(
                    t['on_time'] == true ? 'Completed on time' : 'Completed late${late(t)}',
                    style: TextStyle(fontSize: 12.5, color: t['on_time'] == true ? Brand.completed : Brand.overdue),
                  )
                else if (t['on_time'] == false)
                  Text('Overdue${late(t)}', style: const TextStyle(fontSize: 12.5, color: Brand.overdue)),
                if (t['overdue_reason'] != null)
                  Text('Reason: ${t['overdue_reason']}', style: const TextStyle(fontSize: 12.5, fontStyle: FontStyle.italic)),
              ],
            ),
          ),
        ),
      const SizedBox(height: 30),
    ];
  }
}

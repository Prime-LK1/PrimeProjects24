// Full-screen multi-select people picker with search.
import 'package:material_ui/material_ui.dart';

import '../models.dart';
import '../util.dart';

Future<List<String>?> pickUsers(
  BuildContext context, {
  required String title,
  required List<User> users,
  List<String> selected = const [],
  bool single = false,
}) {
  return Navigator.of(context).push<List<String>>(
    MaterialPageRoute(
      fullscreenDialog: true,
      builder: (_) => _UserPicker(title: title, users: users, selected: selected, single: single),
    ),
  );
}

class _UserPicker extends StatefulWidget {
  final String title;
  final List<User> users;
  final List<String> selected;
  final bool single;
  const _UserPicker({required this.title, required this.users, required this.selected, required this.single});
  @override
  State<_UserPicker> createState() => _UserPickerState();
}

class _UserPickerState extends State<_UserPicker> {
  late final Set<String> chosen = widget.selected.toSet();
  String q = '';

  @override
  Widget build(BuildContext context) {
    final list = widget.users.where((u) => q.isEmpty || u.fullName.toLowerCase().contains(q) || u.email.toLowerCase().contains(q)).toList();
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.title),
        actions: [
          if (!widget.single)
            TextButton(
              onPressed: () => Navigator.pop(context, chosen.toList()),
              child: Text('Done (${chosen.length})', style: const TextStyle(color: Colors.white)),
            ),
        ],
      ),
      body: Column(
        children: [
          Padding(
            padding: const EdgeInsets.all(12),
            child: TextField(
              autofocus: true,
              decoration: const InputDecoration(prefixIcon: Icon(Icons.search), hintText: 'Search people…'),
              onChanged: (v) => setState(() => q = v.trim().toLowerCase()),
            ),
          ),
          Expanded(
            child: list.isEmpty
                ? const EmptyState(Icons.person_search, 'Nobody matches your search.')
                : ListView.builder(
                    itemCount: list.length,
                    itemBuilder: (_, i) {
                      final u = list[i];
                      final on = chosen.contains(u.id);
                      return ListTile(
                        leading: Avatar(u.ref),
                        title: Text(u.fullName),
                        subtitle: Text(u.email),
                        trailing: widget.single ? null : Checkbox(value: on, onChanged: (_) => _toggle(u.id)),
                        onTap: () => widget.single ? Navigator.pop(context, [u.id]) : _toggle(u.id),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }

  void _toggle(String id) => setState(() => chosen.contains(id) ? chosen.remove(id) : chosen.add(id));
}

/// Shows chosen people as chips with a "Choose" button.
class PeopleField extends StatelessWidget {
  final String label;
  final List<User> pool;
  final List<String> value;
  final ValueChanged<List<String>> onChanged;
  final String? help;
  const PeopleField({super.key, required this.label, required this.pool, required this.value, required this.onChanged, this.help});

  @override
  Widget build(BuildContext context) {
    final byId = {for (final u in pool) u.id: u};
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                label,
                style: TextStyle(color: muted(context), fontSize: 12.5, fontWeight: FontWeight.w500),
              ),
            ),
            TextButton.icon(
              icon: const Icon(Icons.person_add_alt, size: 18),
              label: const Text('Choose'),
              onPressed: () async {
                final r = await pickUsers(context, title: label, users: pool, selected: value);
                if (r != null) onChanged(r);
              },
            ),
          ],
        ),
        if (value.isEmpty)
          Text(help ?? 'Nobody chosen', style: TextStyle(color: muted(context), fontSize: 13))
        else
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              for (final id in value)
                if (byId[id] != null)
                  InputChip(
                    avatar: Avatar(byId[id]!.ref, size: 22),
                    label: Text(byId[id]!.fullName),
                    onDeleted: () => onChanged(value.where((x) => x != id).toList()),
                  ),
            ],
          ),
      ],
    );
  }
}

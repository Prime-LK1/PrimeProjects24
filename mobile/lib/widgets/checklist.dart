// Task checklists: the editor in the task form, and the tickable list on the task page.
import 'package:material_ui/material_ui.dart';

import '../models.dart';
import '../theme.dart';
import '../util.dart';
import 'link_text.dart';
import 'mentions.dart' show ProfileTap;

const maxChecklistItems = 100;
final _bullet = RegExp(r'^\s*(?:[-*•☐☑]|\[[ xX]?\]|\d+[.)])\s+');

class _Line {
  final String? id;
  final TextEditingController text;
  final focus = FocusNode();
  _Line([this.id, String t = '']) : text = TextEditingController(text: t);
  void dispose() {
    text.dispose();
    focus.dispose();
  }
}

/// The lines being edited. The form owns it and reads [value] when saving.
class ChecklistController extends ChangeNotifier {
  final List<_Line> _lines;
  ChecklistController(List<ChecklistItem> items) : _lines = [for (final i in items) _Line(i.id, i.text)];

  /// (item id or null for a new line, text); blank lines are left out.
  List<(String?, String)> get value => [
    for (final l in _lines)
      if (l.text.text.trim().isNotEmpty) (l.id, l.text.text.trim()),
  ];

  void add() => _add(null);

  void _add(_Line? after) {
    if (_lines.length >= maxChecklistItems) return;
    final line = _Line();
    _lines.insert(after == null ? _lines.length : _lines.indexOf(after) + 1, line);
    notifyListeners();
    WidgetsBinding.instance.addPostFrameCallback((_) => line.focus.requestFocus());
  }

  void _remove(_Line l) {
    _lines.remove(l);
    notifyListeners();
    WidgetsBinding.instance.addPostFrameCallback((_) => l.dispose());
  }

  /// A pasted list: one item per line.
  void _split(_Line l, String pasted) {
    final parts = pasted.split(RegExp(r'\r?\n')).map((p) => p.replaceFirst(_bullet, '').trim()).where((p) => p.isNotEmpty).toList();
    l.text.text = parts.isEmpty ? '' : parts.removeAt(0);
    var at = _lines.indexOf(l);
    for (final p in parts) {
      if (_lines.length >= maxChecklistItems) break;
      _lines.insert(++at, _Line(null, p));
    }
    notifyListeners();
    if (pasted.endsWith('\n') && parts.isEmpty && l.text.text.isNotEmpty) _add(l); // Enter on keyboards that insert a line break
  }

  @override
  void dispose() {
    for (final l in _lines) {
      l.dispose();
    }
    super.dispose();
  }
}

class ChecklistEditor extends StatelessWidget {
  final ChecklistController controller;
  const ChecklistEditor(this.controller, {super.key});

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final l in controller._lines)
          Padding(
            key: ObjectKey(l),
            padding: const EdgeInsets.only(bottom: 8),
            child: Row(
              children: [
                Icon(Icons.check_box_outline_blank, size: 20, color: muted(context)),
                const SizedBox(width: 8),
                Expanded(
                  child: TextField(
                    controller: l.text,
                    focusNode: l.focus,
                    maxLines: null, // long items wrap; Enter still means "next item"
                    keyboardType: TextInputType.text,
                    textInputAction: TextInputAction.next,
                    textCapitalization: TextCapitalization.sentences,
                    decoration: const InputDecoration(hintText: 'Checklist item', isDense: true),
                    onChanged: (v) {
                      if (v.contains('\n')) controller._split(l, v);
                    },
                    onEditingComplete: () {
                      if (l.text.text.trim().isNotEmpty) controller._add(l);
                    },
                  ),
                ),
                IconButton(tooltip: 'Remove item', icon: const Icon(Icons.close, size: 18), onPressed: () => controller._remove(l)),
              ],
            ),
          ),
        TextButton.icon(onPressed: controller.add, icon: const Icon(Icons.add, size: 18), label: const Text('Add item')),
      ],
    ),
  );
}

/// The list on the task page; tapping a line calls [onTick].
class ChecklistView extends StatelessWidget {
  final List<ChecklistItem> items;
  final void Function(ChecklistItem item, bool done) onTick;
  const ChecklistView(this.items, {super.key, required this.onTick});

  @override
  Widget build(BuildContext context) {
    final done = items.where((i) => i.done).length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        LinearProgressIndicator(
          value: done / items.length,
          minHeight: 4,
          borderRadius: BorderRadius.circular(2),
          color: done == items.length ? Brand.completed : null,
        ),
        const SizedBox(height: 4),
        for (final i in items)
          InkWell(
            key: Key('check-${i.text}'),
            borderRadius: BorderRadius.circular(6),
            onTap: () => onTick(i, !i.done),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(
                    width: 36,
                    height: 36,
                    child: Checkbox(value: i.done, onChanged: (v) => onTick(i, v ?? false)),
                  ),
                  const SizedBox(width: 4),
                  Expanded(
                    child: Padding(
                      padding: const EdgeInsets.only(top: 8, bottom: 4),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          LinkText(
                            i.text,
                            linkColor: Theme.of(context).colorScheme.primary,
                            style: i.done ? TextStyle(decoration: TextDecoration.lineThrough, color: muted(context)) : null,
                          ),
                          if (i.done && i.doneBy != null)
                            ProfileTap(
                              i.doneBy,
                              child: Text(
                                '${i.doneBy!.fullName} · ${fmtRelative(i.doneAt ?? 0)}',
                                style: TextStyle(fontSize: 12, color: muted(context)),
                              ),
                            ),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}

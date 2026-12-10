// @mentions: typing "@" suggests people; the field shows "@Full Name", and MentionTracker.encode
// turns those into the stored form "@[Full Name](user-id)". Tapping a mention opens a profile sheet.
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../models.dart';
import '../screens/chat_view.dart';
import '../util.dart';

final mentionRe = RegExp(r'@\[([^\]\[\n]{1,120})\]\(([A-Za-z0-9-]{1,64})\)');

/// "@[Name](id)" → "@Name" (previews, notifications).
String plainMentions(String text) => text.replaceAllMapped(mentionRe, (m) => '@${m[1]}');

/// Remembers which "@Name"s were picked from the list, to store them with the person's id.
class MentionTracker {
  final _chosen = <String, String>{};
  void pick(String name, String id) => _chosen[name] = id;

  String encode(String text) {
    var out = text;
    final names = _chosen.keys.toList()..sort((a, b) => b.length.compareTo(a.length));
    for (final n in names) {
      out = out.split('@$n').join('@[$n](${_chosen[n]})');
    }
    return out;
  }

  /// Stored text → editable text ("@Name"), remembering the people.
  String decode(String stored) {
    _chosen.clear();
    return stored.replaceAllMapped(mentionRe, (m) {
      _chosen[m[1]!] = m[2]!;
      return '@${m[1]}';
    });
  }
}

/// Suggestion list for a text field: shows while the word before the cursor starts with "@".
class MentionSuggestions extends StatefulWidget {
  const MentionSuggestions({super.key, required this.controller, required this.tracker, required this.pool, this.maxHeight = 200});
  final TextEditingController controller;
  final MentionTracker tracker;
  final List<UserRef> Function() pool;
  final double maxHeight;

  @override
  State<MentionSuggestions> createState() => _MentionSuggestionsState();
}

class _MentionSuggestionsState extends State<MentionSuggestions> {
  List<UserRef> items = [];
  int start = -1;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_update);
  }

  @override
  void dispose() {
    widget.controller.removeListener(_update);
    super.dispose();
  }

  void _update() {
    final c = widget.controller;
    final sel = c.selection.baseOffset;
    final pos = sel < 0 || sel > c.text.length ? c.text.length : sel;
    final before = c.text.substring(0, pos);
    final m = RegExp(r'(?:^|[\s(])@([^\s@][^@\n]{0,40}|)$').firstMatch(before);
    if (m == null || m[1]!.split(' ').length > 3) return _set([], -1);
    final q = m[1]!.toLowerCase().trim();
    final seen = <String>{};
    final list = widget
        .pool()
        .where((u) => seen.add(u.id))
        .where((u) {
          final n = u.fullName.toLowerCase();
          return q.isEmpty || n.startsWith(q) || n.split(RegExp(r'\s+')).any((w) => w.startsWith(q));
        })
        .take(6)
        .toList();
    _set(list, pos - m[1]!.length - 1);
  }

  void _set(List<UserRef> l, int s) {
    if (!mounted) return;
    if (l.isEmpty && items.isEmpty) return;
    setState(() {
      items = l;
      start = s;
    });
  }

  void _pick(UserRef u) {
    final c = widget.controller;
    final sel = c.selection.baseOffset;
    final pos = sel < 0 || sel > c.text.length ? c.text.length : sel;
    final insert = '@${u.fullName} ';
    final text = c.text.substring(0, start) + insert + c.text.substring(pos);
    widget.tracker.pick(u.fullName, u.id);
    c.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: start + insert.length),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (items.isEmpty) return const SizedBox.shrink();
    return Material(
      elevation: 3,
      borderRadius: BorderRadius.circular(10),
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: widget.maxHeight),
        child: ListView(
          shrinkWrap: true,
          padding: const EdgeInsets.symmetric(vertical: 4),
          children: [
            for (final u in items)
              ListTile(
                key: Key('mention-${u.fullName}'),
                dense: true,
                leading: Avatar(u, size: 28),
                title: Text(u.fullName),
                onTap: () => _pick(u),
              ),
          ],
        ),
      ),
    );
  }
}

/// Makes a name or picture open that person's profile sheet when tapped.
class ProfileTap extends StatelessWidget {
  final UserRef? user;
  final Widget child;
  const ProfileTap(this.user, {super.key, required this.child});
  @override
  Widget build(BuildContext context) {
    final u = user;
    if (u == null) return child;
    return GestureDetector(behavior: HitTestBehavior.opaque, onTap: () => showProfileSheet(context, u.id, u.fullName), child: child);
  }
}

/// Profile sheet for a person: picture, name, role, email; "Message" opens a direct chat.
Future<void> showProfileSheet(BuildContext context, String userId, String fallbackName) {
  final s = context.read<AppState>();
  final u = s.users.where((x) => x.id == userId).firstOrNull ?? (s.user?.id == userId ? s.user : null);
  final me = s.isMe(userId);
  return showModalBottomSheet(
    context: context,
    showDragHandle: true,
    builder: (c) => SafeArea(
      child: Padding(
        padding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
        child: u == null
            ? Padding(
                padding: const EdgeInsets.all(16),
                child: Text('$fallbackName is no longer in the user list.', textAlign: TextAlign.center),
              )
            : Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Avatar(u.ref, size: 96),
                  const SizedBox(height: 10),
                  Text(me ? '${u.fullName} (you)' : u.fullName, style: Theme.of(c).textTheme.titleLarge),
                  const SizedBox(height: 4),
                  Chip(label: Text(roleLabel[u.role] ?? u.role), visualDensity: VisualDensity.compact),
                  ListTile(leading: const Icon(Icons.email_outlined), title: Text(u.email), dense: true),
                  if (!u.isActive) const ListTile(leading: Icon(Icons.block), title: Text('Deactivated'), dense: true),
                  if (!me && u.isActive)
                    SizedBox(
                      width: double.infinity,
                      child: FilledButton.icon(
                        icon: const Icon(Icons.chat_bubble_outline),
                        label: const Text('Message'),
                        onPressed: () async {
                          final r = await guard(c, () => api.post('/conversations/direct', {'user_id': u.id}));
                          if (r == null || !c.mounted) return;
                          Navigator.pop(c);
                          if (context.mounted) {
                            Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChatScreen(conversationId: r['id'])));
                          }
                        },
                      ),
                    ),
                ],
              ),
      ),
    ),
  );
}

// Shared helpers: formatting, avatars, badges, dialogs, snackbars.
import 'dart:typed_data';

import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import 'api.dart';
import 'app_state.dart';
import 'models.dart';
import 'theme.dart';
import 'widgets/mentions.dart' show ProfileTap;

const roleLabel = {'super_admin': 'Super Admin', 'admin': 'Admin', 'manager': 'Manager', 'member': 'Member'};
const statusLabel = {'pending': 'Pending', 'ongoing': 'Ongoing', 'overdue': 'Overdue', 'completed': 'Completed'};
const priorityLabel = {'low': 'Low', 'normal': 'Normal', 'high': 'High', 'urgent': 'Urgent'};

DateTime _dt(int ms) => DateTime.fromMillisecondsSinceEpoch(ms);
String fmtDateTime(int ms) => DateFormat('d MMM y, h:mm a').format(_dt(ms));
String fmtShortDate(DateTime d) => DateFormat('d MMM y').format(d);
String fmtTime(int ms) => DateFormat('h:mm a').format(_dt(ms));
String fmtShort(int ms) {
  final d = _dt(ms), now = DateTime.now();
  if (d.year == now.year && d.month == now.month && d.day == now.day) return fmtTime(ms);
  return DateFormat('d MMM').format(d);
}

String fmtDay(int ms) {
  final d = _dt(ms), now = DateTime.now();
  final today = DateTime(now.year, now.month, now.day), day = DateTime(d.year, d.month, d.day);
  final diff = today.difference(day).inDays;
  if (diff == 0) return 'Today';
  if (diff == 1) return 'Yesterday';
  return DateFormat(d.year == now.year ? 'EEE, d MMM' : 'EEE, d MMM y').format(d);
}

/// "in 3 days", "2 hours ago"
String fmtRelative(int ms) {
  final diff = ms - DateTime.now().millisecondsSinceEpoch;
  final abs = diff.abs();
  String unit(int n, String u) => '$n $u${n == 1 ? '' : 's'}';
  final String s;
  if (abs >= 86400000) {
    s = unit((abs / 86400000).round(), 'day');
  } else if (abs >= 3600000) {
    s = unit((abs / 3600000).round(), 'hour');
  } else if (abs >= 60000) {
    s = unit((abs / 60000).round(), 'minute');
  } else {
    return diff >= 0 ? 'in a moment' : 'just now';
  }
  return diff >= 0 ? 'in $s' : '$s ago';
}

String fmtSize(int b) {
  if (b < 1024) return '$b B';
  if (b < 1048576) return '${(b / 1024).toStringAsFixed(0)} KB';
  return '${(b / 1048576).toStringAsFixed(b < 10485760 ? 1 : 0)} MB';
}

String initials(String name) {
  final p = name.trim().split(RegExp(r'\s+')).where((e) => e.isNotEmpty).toList();
  if (p.isEmpty) return '?';
  return (p.first[0] + (p.length > 1 ? p.last[0] : '')).toUpperCase();
}

const _avatarColors = [
  Color(0xFF8A2A2B),
  Color(0xFF6F3A3A),
  Color(0xFF9A5544),
  Color(0xFF7A4A5A),
  Color(0xFF5D4A7A),
  Color(0xFF3F6178),
  Color(0xFF4A6E55),
  Color(0xFF8A6A3A),
  Color(0xFF6A5A52),
  Color(0xFF5A5A5A),
];

/// "just now", "5 min ago", "today at 10:30", "yesterday at 18:05", "3 Dec" (for last seen).
String fmtLastSeen(int ms) {
  final diff = DateTime.now().millisecondsSinceEpoch - ms;
  if (diff < 60000) return 'just now';
  if (diff < 3600000) return '${diff ~/ 60000} min ago';
  final d = DateTime.fromMillisecondsSinceEpoch(ms), now = DateTime.now();
  final today = DateTime(now.year, now.month, now.day);
  final day = DateTime(d.year, d.month, d.day);
  final time = DateFormat.jm().format(d);
  if (day == today) return 'today at $time';
  if (day == today.subtract(const Duration(days: 1))) return 'yesterday at $time';
  return DateFormat(d.year == now.year ? 'd MMM' : 'd MMM y').format(d);
}

class Avatar extends StatelessWidget {
  final UserRef? user;
  final double size;
  final String? text;
  final Color? color;
  const Avatar(this.user, {super.key, this.size = 36, this.text, this.color});
  @override
  Widget build(BuildContext context) {
    var hash = 0;
    for (final c in (user?.id ?? user?.fullName ?? '').codeUnits) {
      hash = (hash * 31 + c) & 0x7fffffff;
    }
    final fallback = CircleAvatar(
      radius: size / 2,
      backgroundColor: color ?? _avatarColors[hash % _avatarColors.length],
      child: Text(
        text ?? initials(user?.fullName ?? ''),
        style: TextStyle(color: Colors.white, fontSize: size * 0.36, fontWeight: FontWeight.w700),
      ),
    );
    // Profile picture, if this person has one (version from the user list).
    final id = user?.id;
    if (id == null || text != null) return fallback;
    int? version;
    try {
      version = context.select<AppState, int?>((s) => s.avatarVersionOf(id));
    } on ProviderNotFoundException {
      return fallback;
    }
    if (version == null) return fallback;
    final v = version;
    return FutureBuilder<Uint8List?>(
      key: ValueKey('$id:$v'),
      future: api.avatarBytes(id, v),
      builder: (_, snap) => snap.data == null
          ? fallback
          : CircleAvatar(radius: size / 2, backgroundColor: Colors.transparent, backgroundImage: MemoryImage(snap.data!)),
    );
  }
}

class StatusBadge extends StatelessWidget {
  final String status;
  const StatusBadge(this.status, {super.key});
  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
    decoration: BoxDecoration(color: Brand.status(status), borderRadius: BorderRadius.circular(11)),
    child: Text(
      statusLabel[status] ?? status,
      style: const TextStyle(color: Colors.white, fontSize: 11.5, fontWeight: FontWeight.w600),
    ),
  );
}

class PriorityTag extends StatelessWidget {
  final String priority;
  const PriorityTag(this.priority, {super.key});
  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      Container(
        width: 8,
        height: 8,
        decoration: BoxDecoration(color: Brand.priority(priority), shape: BoxShape.circle),
      ),
      const SizedBox(width: 5),
      Text(priorityLabel[priority] ?? priority, style: TextStyle(fontSize: 12, color: muted(context))),
    ],
  );
}

class PersonChip extends StatelessWidget {
  final UserRef user;
  const PersonChip(this.user, {super.key});
  @override
  Widget build(BuildContext context) => ProfileTap(
    user,
    child: Container(
      padding: const EdgeInsets.fromLTRB(2, 2, 10, 2),
      decoration: BoxDecoration(color: surface3(context), borderRadius: BorderRadius.circular(16)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Avatar(user, size: 24),
          const SizedBox(width: 6),
          Text(user.fullName, style: const TextStyle(fontSize: 13)),
        ],
      ),
    ),
  );
}

class Badge2 extends StatelessWidget {
  final int count;
  const Badge2(this.count, {super.key});
  @override
  Widget build(BuildContext context) => count <= 0
      ? const SizedBox.shrink()
      : Container(
          constraints: const BoxConstraints(minWidth: 20),
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
          decoration: BoxDecoration(color: Brand.accent, borderRadius: BorderRadius.circular(10)),
          child: Text(
            count > 99 ? '99+' : '$count',
            textAlign: TextAlign.center,
            style: const TextStyle(color: Colors.white, fontSize: 11, fontWeight: FontWeight.w700),
          ),
        );
}

Color muted(BuildContext c) => Theme.of(c).brightness == Brightness.dark ? const Color(0xFFA99B9B) : const Color(0xFF6F6262);
Color surface3(BuildContext c) => Theme.of(c).brightness == Brightness.dark ? const Color(0xFF261C1C) : const Color(0xFFF1EAEA);

class SectionTitle extends StatelessWidget {
  final String text;
  final Widget? trailing;
  const SectionTitle(this.text, {super.key, this.trailing});
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 6),
    child: Row(
      children: [
        Expanded(
          child: Text(
            text.toUpperCase(),
            style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, letterSpacing: 0.5, color: muted(context)),
          ),
        ),
        ?trailing,
      ],
    ),
  );
}

void toast(BuildContext context, String msg, {bool error = false}) {
  final m = ScaffoldMessenger.maybeOf(context);
  m?.hideCurrentSnackBar();
  m?.showSnackBar(
    SnackBar(
      content: Text(msg),
      backgroundColor: error ? Brand.overdue : null,
      behavior: SnackBarBehavior.floating,
      duration: Duration(seconds: error ? 5 : 3),
    ),
  );
}

void toastError(BuildContext context, Object e) => toast(context, e.toString(), error: true);

Future<bool> confirm(BuildContext context, String title, String text, {String ok = 'OK', bool danger = false}) async {
  final r = await showDialog<bool>(
    context: context,
    builder: (c) => AlertDialog(
      title: Text(title),
      content: Text(text),
      actions: [
        TextButton(onPressed: () => Navigator.pop(c, false), child: const Text('Cancel')),
        FilledButton(
          style: danger ? FilledButton.styleFrom(backgroundColor: Brand.overdue) : null,
          onPressed: () => Navigator.pop(c, true),
          child: Text(ok),
        ),
      ],
    ),
  );
  return r ?? false;
}

/// Runs an async action, showing errors as a snackbar. Returns null on failure.
Future<T?> guard<T>(BuildContext context, Future<T> Function() fn) async {
  try {
    return await fn();
  } catch (e) {
    if (context.mounted) toastError(context, e);
    return null;
  }
}

class EmptyState extends StatelessWidget {
  final IconData icon;
  final String text;
  const EmptyState(this.icon, this.text, {super.key});
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(32),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 48, color: muted(context).withValues(alpha: 0.5)),
          const SizedBox(height: 10),
          Text(
            text,
            textAlign: TextAlign.center,
            style: TextStyle(color: muted(context)),
          ),
        ],
      ),
    ),
  );
}

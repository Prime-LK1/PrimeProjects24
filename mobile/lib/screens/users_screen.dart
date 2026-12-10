// Users tab (Managers and above): sign-ups waiting for approval, directory,
// add users, roles, task permissions, activate/deactivate, password resets.
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';
import '../widgets/mentions.dart' show ProfileTap;

class UsersScreen extends StatefulWidget {
  final bool standalone; // opened from a notification (has a back button)
  const UsersScreen({super.key, this.standalone = false});
  @override
  State<UsersScreen> createState() => _UsersScreenState();
}

class _UsersScreenState extends State<UsersScreen> {
  String q = '';

  @override
  void initState() {
    super.initState();
    context.read<AppState>().loadUsers().catchError((_) {});
  }

  Future<void> _reload() => context.read<AppState>().loadUsers();

  Future<void> _approve(User u) async {
    if (await guard(context, () => api.post('/users/${u.id}/approve')) != null && mounted) {
      toast(context, '${u.fullName} approved — they\'ve been emailed and can sign in now');
      _reload();
    }
  }

  Future<void> _reject(User u) async {
    if (!await confirm(
      context,
      'Reject sign-up?',
      '${u.fullName} (${u.email}) will be removed and told by email that the request wasn\'t approved.',
      ok: 'Reject',
      danger: true,
    ))
      return;
    if (mounted && await guard(context, () => api.post('/users/${u.id}/reject')) != null) _reload();
  }

  Future<void> _addUser() async {
    final s = context.read<AppState>();
    final r = await Navigator.push<Map<String, dynamic>>(
      context,
      MaterialPageRoute(fullscreenDialog: true, builder: (_) => _AddUserScreen(state: s)),
    );
    if (r == null || !mounted) return;
    final u = User.fromJson(r['user']);
    toast(
      context,
      r['email_sent'] == true
          ? '${u.fullName} was added and emailed a one-time password'
          : '${u.fullName} was added, but the email failed. Use "Reset password" to send it again.',
      error: r['email_sent'] != true,
    );
    _reload();
  }

  void _openUser(User u) => Navigator.push(context, MaterialPageRoute(builder: (_) => _UserDetailScreen(userId: u.id)));

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final pending = s.users.where((u) => u.pendingApproval).toList();
    final list = s.users
        .where((u) => !u.pendingApproval && (q.isEmpty || u.fullName.toLowerCase().contains(q) || u.email.toLowerCase().contains(q)))
        .toList();
    return Scaffold(
      appBar: AppBar(title: const Text('Users'), automaticallyImplyLeading: widget.standalone),
      floatingActionButton: s.canManageUsers
          ? FloatingActionButton.extended(
              heroTag: 'fab-users',
              onPressed: _addUser,
              icon: const Icon(Icons.person_add_alt),
              label: const Text('Add user'),
            )
          : null,
      body: RefreshIndicator(
        onRefresh: _reload,
        child: ListView(
          padding: const EdgeInsets.only(bottom: 90),
          children: [
            Padding(
              padding: const EdgeInsets.all(12),
              child: TextField(
                decoration: const InputDecoration(prefixIcon: Icon(Icons.search), hintText: 'Search people…', isDense: true),
                onChanged: (v) => setState(() => q = v.trim().toLowerCase()),
              ),
            ),
            if (pending.isNotEmpty && s.canManageUsers)
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                child: Card(
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(10),
                    side: const BorderSide(color: Brand.maroon),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text('Waiting for approval (${pending.length})', style: Theme.of(context).textTheme.titleSmall),
                        for (final u in pending) ...[
                          const Divider(),
                          Row(
                            children: [
                              ProfileTap(u.ref, child: Avatar(u.ref, size: 32)),
                              const SizedBox(width: 10),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(u.fullName),
                                    Text(
                                      '${u.email}\nsigned up ${fmtDateTime(u.createdAt)}',
                                      style: TextStyle(fontSize: 12, color: muted(context)),
                                    ),
                                  ],
                                ),
                              ),
                            ],
                          ),
                          const SizedBox(height: 8),
                          Row(
                            mainAxisAlignment: MainAxisAlignment.end,
                            children: [
                              TextButton(
                                style: TextButton.styleFrom(foregroundColor: Brand.overdue),
                                onPressed: () => _reject(u),
                                child: const Text('Reject'),
                              ),
                              const SizedBox(width: 8),
                              FilledButton(onPressed: () => _approve(u), child: const Text('Approve')),
                            ],
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            for (final u in list)
              ListTile(
                tileColor: Theme.of(context).colorScheme.surface,
                leading: ProfileTap(
                  u.ref,
                  child: Opacity(opacity: u.isActive ? 1 : 0.5, child: Avatar(u.ref)),
                ),
                title: Text(u.fullName + (s.isMe(u.id) ? ' (you)' : ''), style: TextStyle(color: u.isActive ? null : muted(context))),
                subtitle: Text(
                  '${roleLabel[u.role]} · ${!u.isActive
                      ? 'Deactivated'
                      : u.mustChangePassword
                      ? 'Waiting for first sign-in'
                      : u.email}',
                ),
                trailing: const Icon(Icons.chevron_right),
                onTap: () => _openUser(u),
              ),
          ],
        ),
      ),
    );
  }
}

class _UserDetailScreen extends StatelessWidget {
  final String userId;
  const _UserDetailScreen({required this.userId});

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final u = s.users.where((x) => x.id == userId).firstOrNull;
    if (u == null) return Scaffold(appBar: AppBar(), body: const EmptyState(Icons.person_off, 'User not found'));
    final modify = !s.isMe(u.id) && s.canModifyUser(u.role);
    final admin = u.role == 'admin' || u.role == 'super_admin';

    Future<void> update(Map<String, dynamic> body, String done) async {
      if (await guard(context, () => api.patch('/users/${u.id}', body)) != null) {
        await s.loadUsers();
        if (context.mounted) toast(context, done);
      }
    }

    return Scaffold(
      appBar: AppBar(title: Text(u.fullName)),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Row(
            children: [
              Avatar(u.ref, size: 56),
              const SizedBox(width: 14),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(u.fullName, style: Theme.of(context).textTheme.titleLarge),
                    Text(u.email, style: TextStyle(color: muted(context))),
                    Text(
                      '${!u.isActive
                          ? 'Deactivated'
                          : u.mustChangePassword
                          ? 'Waiting for first sign-in'
                          : 'Active'}${u.registeredVia == 'self' ? ' · signed up' : ''}'
                      '${u.lastLoginAt != null ? ' · last sign-in ${fmtShort(u.lastLoginAt!)}' : ''}',
                      style: TextStyle(fontSize: 12, color: muted(context)),
                    ),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 20),
          if (modify)
            DropdownButtonFormField<String>(
              initialValue: u.role,
              decoration: const InputDecoration(labelText: 'Role'),
              items: [
                for (final e in roleLabel.entries)
                  if (s.canAssignRole(e.key) || e.key == u.role) DropdownMenuItem(value: e.key, child: Text(e.value)),
              ],
              onChanged: (r) async {
                if (r == null || r == u.role) return;
                final note = r == 'admin' || r == 'super_admin' ? '' : ' Their task permissions are reset to the defaults for that role.';
                if (await confirm(context, 'Change role?', '${u.fullName} will become ${roleLabel[r]}.$note', ok: 'Change role')) {
                  await update({'role': r}, 'Role updated');
                }
              },
            )
          else
            ListTile(contentPadding: EdgeInsets.zero, title: const Text('Role'), trailing: Text(roleLabel[u.role] ?? u.role)),
          const SizedBox(height: 12),
          const SectionTitle('Task permissions'),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Can create tasks'),
            subtitle: admin ? const Text('Administrators always can') : null,
            value: u.canCreateTasks,
            onChanged: admin || !(modify && s.canManageUsers)
                ? null
                : (v) => update({'can_create_tasks': v}, '${u.fullName} ${v ? 'can now' : 'can no longer'} create tasks'),
          ),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Can delete tasks they created'),
            subtitle: admin ? const Text('Administrators always can') : null,
            value: u.canDeleteTasks,
            onChanged: admin || !(modify && s.canManageUsers)
                ? null
                : (v) => update({'can_delete_tasks': v}, '${u.fullName} ${v ? 'can now' : 'can no longer'} delete tasks'),
          ),
          const SizedBox(height: 16),
          if (!s.isMe(u.id) && u.isActive && s.canResetPassword(u.role))
            OutlinedButton.icon(
              icon: const Icon(Icons.lock_reset),
              label: const Text('Reset password'),
              onPressed: () async {
                if (!await confirm(
                  context,
                  'Reset password?',
                  'A new one-time password will be emailed to ${u.email}, and ${u.fullName} will be signed out of all devices.',
                  ok: 'Reset & email',
                ))
                  return;
                if (!context.mounted) return;
                final r = await guard(context, () => api.post('/users/${u.id}/reset-password'));
                if (r != null && context.mounted)
                  toast(
                    context,
                    r['email_sent'] == true ? 'New one-time password emailed' : 'Password reset, but the email could not be sent',
                    error: r['email_sent'] != true,
                  );
                s.loadUsers();
              },
            ),
          const SizedBox(height: 8),
          if (modify)
            OutlinedButton.icon(
              style: OutlinedButton.styleFrom(foregroundColor: u.isActive ? Brand.overdue : null),
              icon: Icon(u.isActive ? Icons.block : Icons.check_circle_outline),
              label: Text(u.isActive ? 'Deactivate' : 'Activate'),
              onPressed: () async {
                final deactivate = u.isActive;
                final ok = await confirm(
                  context,
                  deactivate ? 'Deactivate user?' : 'Activate user?',
                  deactivate
                      ? '${u.fullName} will be signed out everywhere and can no longer sign in.'
                      : '${u.fullName} will be able to sign in again.',
                  ok: deactivate ? 'Deactivate' : 'Activate',
                  danger: deactivate,
                );
                if (ok) await update({'is_active': !deactivate}, deactivate ? 'User deactivated' : 'User activated');
              },
            ),
        ],
      ),
    );
  }
}

class _AddUserScreen extends StatefulWidget {
  final AppState state;
  const _AddUserScreen({required this.state});
  @override
  State<_AddUserScreen> createState() => _AddUserScreenState();
}

class _AddUserScreenState extends State<_AddUserScreen> {
  final email = TextEditingController(), name = TextEditingController();
  String role = 'member';
  bool create = false, delete = false, busy = false;

  bool get _admin => role == 'admin' || role == 'super_admin';
  void _syncRights() {
    create = delete = _admin || role == 'manager';
  }

  Future<void> _save() async {
    setState(() => busy = true);
    final r = await guard(
      context,
      () => api.post('/users', {
        'email': email.text.trim(),
        'full_name': name.text.trim(),
        'role': role,
        'can_create_tasks': create,
        'can_delete_tasks': delete,
      }),
    );
    if (mounted) setState(() => busy = false);
    if (r != null && mounted) Navigator.pop(context, Map<String, dynamic>.from(r));
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Add user')),
    body: ListView(
      padding: const EdgeInsets.all(16),
      children: [
        TextField(
          controller: email,
          keyboardType: TextInputType.emailAddress,
          decoration: const InputDecoration(labelText: 'Email'),
        ),
        const SizedBox(height: 12),
        TextField(
          controller: name,
          decoration: const InputDecoration(labelText: 'Full name'),
        ),
        const SizedBox(height: 12),
        DropdownButtonFormField<String>(
          initialValue: role,
          decoration: const InputDecoration(labelText: 'Role'),
          items: [
            for (final e in roleLabel.entries)
              if (widget.state.canAssignRole(e.key)) DropdownMenuItem(value: e.key, child: Text(e.value)),
          ],
          onChanged: (v) => setState(() {
            role = v ?? 'member';
            _syncRights();
          }),
        ),
        const SizedBox(height: 8),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: const Text('Can create tasks'),
          value: create,
          onChanged: _admin ? null : (v) => setState(() => create = v),
        ),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: const Text('Can delete tasks they created'),
          value: delete,
          onChanged: _admin ? null : (v) => setState(() => delete = v),
        ),
        const SizedBox(height: 8),
        Text(
          'A one-time password is generated and emailed to the user. They choose their own password at first sign-in.',
          style: TextStyle(fontSize: 12.5, color: muted(context)),
        ),
        const SizedBox(height: 20),
        FilledButton(onPressed: busy ? null : _save, child: Text(busy ? 'Creating…' : 'Create & email password')),
      ],
    ),
  );
}

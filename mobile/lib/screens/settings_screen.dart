// Settings: profile, appearance, notifications, password, server, sign out.
import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:image_picker/image_picker.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../version.dart';
import '../api.dart';
import '../app_state.dart';
import '../push.dart';
import '../theme.dart';
import '../util.dart';
import 'auth_screens.dart';
import 'reports_screen.dart';

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    final u = s.user!;
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Row(
                children: [
                  InkWell(
                    key: const Key('change-photo'),
                    customBorder: const CircleBorder(),
                    onTap: () => changeProfilePhoto(context),
                    child: Stack(
                      children: [
                        Avatar(u.ref, size: 64),
                        Positioned(
                          right: 0,
                          bottom: 0,
                          child: Container(
                            padding: const EdgeInsets.all(4),
                            decoration: BoxDecoration(
                              color: Theme.of(context).colorScheme.primary,
                              shape: BoxShape.circle,
                              border: Border.all(color: Theme.of(context).colorScheme.surface, width: 2),
                            ),
                            child: const Icon(Icons.photo_camera, size: 14, color: Colors.white),
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 14),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(u.fullName, style: Theme.of(context).textTheme.titleMedium),
                        Text('${u.email} · ${roleLabel[u.role]}', style: TextStyle(fontSize: 12.5, color: muted(context))),
                      ],
                    ),
                  ),
                  IconButton(
                    tooltip: 'Change name',
                    icon: const Icon(Icons.edit_outlined),
                    onPressed: () async {
                      final c = TextEditingController(text: u.fullName);
                      final name = await showDialog<String>(
                        context: context,
                        builder: (ctx) => AlertDialog(
                          title: const Text('Display name'),
                          content: TextField(controller: c, autofocus: true),
                          actions: [
                            TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
                            FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: const Text('Save')),
                          ],
                        ),
                      );
                      if (name == null || !context.mounted) return;
                      if (await guard(context, () => api.patch('/users/${u.id}', {'full_name': name})) != null) {
                        await s.reloadMe();
                        if (context.mounted) toast(context, 'Name updated');
                      }
                    },
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 16),
          if (s.canRunReports) ...[
            Card(
              child: ListTile(
                leading: const Icon(Icons.bar_chart),
                title: const Text('Task reports'),
                subtitle: const Text('Summary, people, overdue reasons · Excel / CSV'),
                trailing: const Icon(Icons.chevron_right),
                onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const ReportsScreen())),
              ),
            ),
            const SizedBox(height: 16),
          ],
          const SectionTitle('Appearance'),
          SegmentedButton<ThemeMode>(
            segments: const [
              ButtonSegment(value: ThemeMode.system, label: Text('Auto'), icon: Icon(Icons.brightness_auto)),
              ButtonSegment(value: ThemeMode.light, label: Text('Light'), icon: Icon(Icons.light_mode)),
              ButtonSegment(value: ThemeMode.dark, label: Text('Dark'), icon: Icon(Icons.dark_mode)),
            ],
            selected: {s.themeMode},
            onSelectionChanged: (v) => s.setTheme(v.first),
          ),
          const SizedBox(height: 16),
          const SectionTitle('Notifications'),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Show notifications'),
            subtitle: const Text('New messages, assigned tasks and status changes while the app is open'),
            value: s.notificationsOn,
            onChanged: s.setNotifications,
          ),
          Text(
            Push.firebaseReady
                ? 'Background notifications are on: you\'re notified even when the app is closed.'
                : 'Background notifications (when the app is closed) aren\'t set up in this build. See mobile/README.md.',
            style: TextStyle(fontSize: 12.5, color: muted(context)),
          ),
          const SizedBox(height: 16),
          const SectionTitle('Change password'),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: ChangePasswordForm(onDone: (_) => toast(context, 'Password changed. Other devices were signed out.')),
            ),
          ),
          const SizedBox(height: 16),
          const SectionTitle('About'),
          Text(
            appBuild == 0 ? 'PrimeProjects24 · development build' : 'PrimeProjects24 · version $appVersion (build $appBuild)',
            style: TextStyle(color: muted(context)),
          ),
          const SizedBox(height: 20),
          OutlinedButton.icon(
            style: OutlinedButton.styleFrom(foregroundColor: Brand.overdue),
            icon: const Icon(Icons.logout),
            label: const Text('Sign out'),
            onPressed: () async {
              if (await confirm(context, 'Sign out?', 'You\'ll need to sign in again on this phone.', ok: 'Sign out')) s.signOut();
            },
          ),
          const SizedBox(height: 30),
        ],
      ),
    );
  }
}

/// Profile photo: gallery / camera (phones) or a file (computers), or remove it.
Future<void> changeProfilePhoto(BuildContext context) async {
  final s = context.read<AppState>();
  final phone = Platform.isAndroid || Platform.isIOS;
  final has = s.user?.avatarVersion != null;
  final choice = await showModalBottomSheet<String>(
    context: context,
    showDragHandle: true,
    builder: (c) => SafeArea(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ListTile(
            leading: const Icon(Icons.photo_library_outlined),
            title: Text(phone ? 'Choose from gallery' : 'Choose a picture'),
            onTap: () => Navigator.pop(c, 'gallery'),
          ),
          if (phone)
            ListTile(
              leading: const Icon(Icons.photo_camera_outlined),
              title: const Text('Take a photo'),
              onTap: () => Navigator.pop(c, 'camera'),
            ),
          if (has)
            ListTile(
              leading: const Icon(Icons.delete_outline, color: Brand.overdue),
              title: const Text('Remove photo', style: TextStyle(color: Brand.overdue)),
              onTap: () => Navigator.pop(c, 'remove'),
            ),
        ],
      ),
    ),
  );
  if (choice == null || !context.mounted) return;
  Object? r;
  if (choice == 'remove') {
    r = await guard<dynamic>(context, () => api.del('/me/avatar'));
  } else {
    String? name;
    List<int>? bytes;
    if (phone) {
      final x = await ImagePicker().pickImage(
        source: choice == 'camera' ? ImageSource.camera : ImageSource.gallery,
        maxWidth: 1600,
        maxHeight: 1600,
        imageQuality: 90,
      );
      if (x != null) (name, bytes) = (x.name, await x.readAsBytes());
    } else {
      final f = await FilePicker.pickFiles(type: FileType.image);
      if (f.isNotEmpty) (name, bytes) = (f.first.name, await f.first.readAsBytes());
    }
    if (bytes == null || !context.mounted) return;
    final b = bytes;
    r = await guard(context, () => api.setAvatar(name ?? 'photo.jpg', b));
  }
  if (r == null || !context.mounted) return;
  await s.reloadMe();
  await s.loadUsers().catchError((_) {});
  if (context.mounted) toast(context, choice == 'remove' ? 'Profile photo removed' : 'Profile photo updated');
}

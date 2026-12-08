// App-wide state: signed-in user, user directory, chat list, badges, theme,
// live events and notifications.
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'api.dart';
import 'live.dart';
import 'models.dart';
import 'push.dart';
import 'version.dart';
import 'widgets/mentions.dart';

class AppState extends ChangeNotifier with WidgetsBindingObserver {
  User? user;
  List<User> users = [];
  List<Conversation> convs = [];
  int notifUnread = 0;
  ThemeMode themeMode = ThemeMode.system;
  bool notificationsOn = true;
  bool booting = true;
  bool offline = false;

  /// Newer app build offered by the server ({build, version, download_url}), or null.
  Map<String, dynamic>? update;
  bool updateDismissed = false; // "Later" — until the app is opened again

  /// Conversation currently on screen (no notification for it).
  String? openConversation;
  bool foreground = true;

  /// Where a tapped notification wants to go: {'task_id'|'conversation_id'|'kind': …}.
  final navigateTo = StreamController<Map<String, dynamic>>.broadcast();

  StreamSubscription? _liveSub, _onlineSub;
  Timer? _convTimer;

  // ---------- permissions (same rules as the server) ----------
  int get rank => user?.rank ?? 0;
  bool get canManageUsers => rank >= 3;
  bool get canViewUsers => rank >= 2;
  bool get seesAllTasks => rank >= 3;
  bool get canCreateTasks => user?.canCreateTasks ?? false;
  Map<String, dynamic> config = {};
  bool get canRunReports {
    const ranks = {'super_admin': 4, 'admin': 3, 'manager': 2, 'member': 1};
    return rank >= (ranks[config['report_min_role']] ?? 2);
  }

  bool canAssignRole(String r) => user?.role == 'super_admin' || (user?.role == 'admin' && r != 'super_admin');
  bool canModifyUser(String targetRole) {
    const ranks = {'super_admin': 4, 'admin': 3, 'manager': 2, 'member': 1};
    return user?.role == 'super_admin' || (rank >= 3 && (ranks[targetRole] ?? 1) < rank);
  }

  bool canResetPassword(String targetRole) {
    const ranks = {'super_admin': 4, 'admin': 3, 'manager': 2, 'member': 1};
    return user?.role == 'super_admin' || (rank >= 2 && (ranks[targetRole] ?? 1) < rank);
  }

  bool isMe(String? id) => id != null && id == user?.id;
  List<User> get activeUsers => users.where((u) => u.isActive && !u.pendingApproval).toList();
  int get chatUnread => convs.where((c) => !c.muted).fold(0, (n, c) => n + c.unreadCount);

  // ---------- startup / sign-in ----------
  Future<void> boot() async {
    WidgetsBinding.instance.addObserver(this);
    final p = await SharedPreferences.getInstance();
    themeMode = ThemeMode.values.byName(p.getString('pp24.theme') ?? 'system');
    notificationsOn = p.getBool('pp24.notify') ?? true;
    await api.load();
    api.onSignedOut = () {
      _stop();
      user = null;
      notifyListeners();
    };
    Push.onOpen = (data) => navigateTo.add(data);
    await Push.init();
    if (api.signedIn) {
      try {
        user = User.fromJson(await api.get('/me'));
        if (!user!.mustChangePassword) await _startSession();
      } on ApiException catch (e) {
        if (e.status == 0) offline = true;
        if (e.status == 401) user = null;
      }
    }
    booting = false;
    notifyListeners();
  }

  Future<void> retryOffline() async {
    offline = false;
    booting = true;
    notifyListeners();
    _stop();
    await boot();
  }

  /// Call after sign-in / password change / approved sign-up.
  Future<void> signedIn(User u) async {
    user = u;
    if (!u.mustChangePassword) await _startSession();
    notifyListeners();
  }

  Future<void> _startSession() async {
    try {
      config = Map<String, dynamic>.from(await api.get('/config'));
    } catch (_) {}
    await Future.wait([loadUsers(), loadConvs(), loadNotifCount()].map((f) => f.catchError((_) {})));
    checkUpdate();
    _liveSub ??= live.events.listen(_onEvent);
    _onlineSub ??= live.online.stream.listen((on) {
      offline = !on;
      if (on) refreshAll();
      notifyListeners();
    });
    live.start();
    Push.registerDevice();
  }

  void _stop() {
    live.stop();
    _liveSub?.cancel();
    _onlineSub?.cancel();
    _liveSub = _onlineSub = null;
    users = [];
    convs = [];
    notifUnread = 0;
  }

  Future<void> signOut() async {
    await Push.unregisterDevice();
    try {
      if (api.refresh != null) await api.post('/auth/logout', {'refresh_token': api.refresh});
    } catch (_) {}
    await api.clearTokens();
    _stop();
    user = null;
    notifyListeners();
  }

  Future<void> reloadMe() async {
    user = User.fromJson(await api.get('/me'));
    notifyListeners();
  }

  // ---------- "a new version is available" ----------
  void dismissUpdate() {
    updateDismissed = true;
    notifyListeners();
  }

  Future<void> checkUpdate() async {
    if (appBuild == 0) return; // development build
    try {
      _offerUpdate(Map<String, dynamic>.from(await api.get('/app-version')));
    } catch (_) {}
  }

  Future<void> _offerUpdate(Map<String, dynamic> r) async {
    final build = (r['build'] as num?)?.toInt() ?? 0;
    if (appBuild == 0 || build <= appBuild) return;
    update = r;
    notifyListeners();
    final p = await SharedPreferences.getInstance();
    if (p.getInt('pp24.updateNotified') != build) {
      p.setInt('pp24.updateNotified', build);
      Push.show('PrimeProjects24 ${r['version']} is available', 'Tap to download the new version.', payload: 'update|');
    }
  }

  // ---------- data ----------
  Future<void> loadUsers() async {
    users = (await api.get('/users') as List).map((e) => User.fromJson(e)).toList();
    _avatarVersions = {for (final u in users) u.id: u.avatarVersion};
    notifyListeners();
  }

  /// Profile picture versions by user id (from the user list; mine from my profile).
  Map<String, int?> _avatarVersions = {};
  User? userById(String id) => users.where((u) => u.id == id).firstOrNull;
  int? avatarVersionOf(String id) => user?.id == id ? user?.avatarVersion : _avatarVersions[id];

  Future<void> loadConvs() async {
    convs = (await api.get('/conversations') as List).map((e) => Conversation.fromJson(e)).toList();
    notifyListeners();
  }

  void loadConvsSoon() {
    _convTimer?.cancel();
    _convTimer = Timer(const Duration(milliseconds: 300), () => loadConvs().catchError((_) {}));
  }

  Future<void> loadNotifCount() async {
    notifUnread = ((await api.get('/notifications/unread-count'))['unread'] as num).toInt();
    notifyListeners();
  }

  void refreshAll() {
    loadConvsSoon();
    loadUsers().catchError((_) {});
    checkUpdate();
    loadNotifCount().catchError((_) {});
  }

  void markConversationRead(String id) {
    for (final c in convs) {
      if (c.id == id) c.unreadCount = 0;
    }
    notifyListeners();
  }

  // ---------- settings ----------
  Future<void> setTheme(ThemeMode m) async {
    themeMode = m;
    (await SharedPreferences.getInstance()).setString('pp24.theme', m.name);
    notifyListeners();
  }

  Future<void> setNotifications(bool on) async {
    notificationsOn = on;
    (await SharedPreferences.getInstance()).setBool('pp24.notify', on);
    notifyListeners();
  }

  // ---------- live events ----------
  void _onEvent(Map<String, dynamic> e) {
    switch (e['type']) {
      case 'message_new':
        final m = Message.fromJson(e['message']);
        final muted = e['muted'] == true;
        Conversation? c;
        for (final x in convs) {
          if (x.id == m.conversationId) c = x;
        }
        if (c != null && m.sender != null && !isMe(m.sender!.id) && openConversation != c.id) c.unreadCount++;
        notifyListeners();
        loadConvsSoon();
        if (isMe(m.sender?.id) || muted || m.isSystem || !notificationsOn) return;
        if (openConversation == m.conversationId && foreground) return;
        final where = c != null && c.kind != 'direct' ? ' · ${c.name}' : '';
        final body = m.body.isNotEmpty ? plainMentions(m.body) : '📎 ${m.attachments.map((a) => a.fileName).join(', ')}';
        Push.show('${m.sender?.fullName ?? 'New message'}$where', body, payload: 'conversation_id|${m.conversationId}');
      case 'notification_new':
        final n = AppNotification.fromJson(e['notification']);
        notifUnread++;
        notifyListeners();
        if (notificationsOn) {
          final payload = n.data['task_id'] != null
              ? 'task_id|${n.data['task_id']}'
              : n.kind == 'user_signup'
              ? 'kind|user_signup'
              : null;
          Push.show(n.title, n.body, payload: payload);
        }
      case 'conversation_updated' || 'conversation_removed':
        loadConvsSoon();
      case 'account_updated':
        reloadMe().catchError((_) {});
      case 'users_changed':
        loadUsers().catchError((_) {});
      case 'app_update':
        _offerUpdate(e);
      case 'presence':
        for (final u in users) {
          if (u.id == e['user_id']) {
            u.online = e['online'] == true;
            u.lastSeenAt = (e['last_seen_at'] as num?)?.toInt() ?? u.lastSeenAt;
          }
        }
        notifyListeners();
    }
  }

  // App to background → disconnect (server pushes instead); back → reconnect.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final s = state;
    foreground = s == AppLifecycleState.resumed;
    if (user == null || user!.mustChangePassword) return;
    if (s == AppLifecycleState.paused || s == AppLifecycleState.detached) {
      live.stop();
    } else if (s == AppLifecycleState.resumed) {
      live.start();
      refreshAll();
    }
  }
}

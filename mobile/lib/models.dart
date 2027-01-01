// Data returned by the PrimeProjects24 server (timestamps are epoch milliseconds).

typedef Json = Map<String, dynamic>;

int _i(dynamic v) => (v as num?)?.toInt() ?? 0;
int? _io(dynamic v) => (v as num?)?.toInt();

class UserRef {
  final String id;
  final String fullName;
  const UserRef(this.id, this.fullName);
  factory UserRef.fromJson(Json j) => UserRef(j['id'] as String, j['full_name'] as String? ?? '');
}

class User {
  final String id, email, fullName, role, registeredVia;
  final bool isActive, mustChangePassword, pendingApproval, canCreateTasks, canDeleteTasks;
  final int createdAt;
  final int? lastLoginAt;
  final int? avatarVersion;
  bool online; // has an app open (live: presence events)
  int? lastSeenAt;
  User.fromJson(Json j)
    : id = j['id'],
      email = j['email'],
      fullName = j['full_name'],
      role = j['role'],
      registeredVia = j['registered_via'] ?? 'admin',
      isActive = j['is_active'] ?? true,
      mustChangePassword = j['must_change_password'] ?? false,
      pendingApproval = j['pending_approval'] ?? false,
      canCreateTasks = j['can_create_tasks'] ?? false,
      canDeleteTasks = j['can_delete_tasks'] ?? false,
      createdAt = _i(j['created_at']),
      lastLoginAt = _io(j['last_login_at']),
      avatarVersion = _io(j['avatar_version']),
      online = j['online'] ?? false,
      lastSeenAt = _io(j['last_seen_at']);
  UserRef get ref => UserRef(id, fullName);
  int get rank => const {'super_admin': 4, 'admin': 3, 'manager': 2, 'member': 1}[role] ?? 1;
}

class Attachment {
  final String id, fileName, mimeType;
  final int sizeBytes, createdAt;
  final int? expiresAt;
  final bool expired;
  final UserRef uploader;
  Attachment.fromJson(Json j)
    : id = j['id'],
      fileName = j['file_name'],
      mimeType = j['mime_type'],
      sizeBytes = _i(j['size_bytes']),
      createdAt = _i(j['created_at']),
      expiresAt = _io(j['expires_at']),
      expired = j['expired'] ?? false,
      uploader = UserRef.fromJson(j['uploader']);
  bool get isImage => mimeType.startsWith('image/') && !expired;
}

class TaskSummary {
  final String id, title, priority, status;
  final int deadline, createdAt, updatedAt;
  final int? completedAt;
  final UserRef createdBy;
  final List<UserRef> assignees;
  final int watcherCount;
  final int checklistDone, checklistTotal;
  TaskSummary.fromJson(Json j)
    : id = j['id'],
      title = j['title'],
      priority = j['priority'],
      status = j['status'],
      deadline = _i(j['deadline']),
      createdAt = _i(j['created_at']),
      updatedAt = _i(j['updated_at']),
      completedAt = _io(j['completed_at']),
      createdBy = UserRef.fromJson(j['created_by']),
      assignees = (j['assignees'] as List? ?? []).map((e) => UserRef.fromJson(e)).toList(),
      watcherCount = _i(j['watcher_count']),
      checklistDone = _i(j['checklist_done'] ?? 0),
      checklistTotal = _i(j['checklist_total'] ?? 0);
}

class ChecklistItem {
  final String id, text;
  final bool done;
  final UserRef? doneBy;
  final int? doneAt;
  const ChecklistItem(this.id, this.text, {this.done = false, this.doneBy, this.doneAt});
  ChecklistItem.fromJson(Json j)
    : id = j['id'],
      text = j['text'],
      done = j['done'] ?? false,
      doneBy = j['done_by'] == null ? null : UserRef.fromJson(j['done_by']),
      doneAt = _io(j['done_at']);
}

class StatusChange {
  final String? fromStatus;
  final String toStatus;
  final UserRef? changedBy;
  final String? reason;
  final int createdAt;
  StatusChange.fromJson(Json j)
    : fromStatus = j['from_status'],
      toStatus = j['to_status'],
      changedBy = j['changed_by'] == null ? null : UserRef.fromJson(j['changed_by']),
      reason = j['reason'],
      createdAt = _i(j['created_at']);
}

class TaskDetail extends TaskSummary {
  final String description, conversationId;
  final List<UserRef> watchers;
  final UserRef? completedBy;
  final String? overdueReason;
  final List<ChecklistItem> checklist;
  final List<Attachment> attachments;
  final List<StatusChange> history;
  final bool canEdit, canChangeStatus, canDelete;
  TaskDetail.fromJson(super.j)
    : description = j['description'] ?? '',
      conversationId = j['conversation_id'],
      watchers = (j['watchers'] as List? ?? []).map((e) => UserRef.fromJson(e)).toList(),
      completedBy = j['completed_by'] == null ? null : UserRef.fromJson(j['completed_by']),
      overdueReason = j['overdue_reason'],
      checklist = (j['checklist'] as List? ?? []).map((e) => ChecklistItem.fromJson(e)).toList(),
      attachments = (j['attachments'] as List? ?? []).map((e) => Attachment.fromJson(e)).toList(),
      history = (j['history'] as List? ?? []).map((e) => StatusChange.fromJson(e)).toList(),
      canEdit = j['can_edit'] ?? false,
      canChangeStatus = j['can_change_status'] ?? false,
      canDelete = j['can_delete'] ?? false,
      super.fromJson();
}

class Message {
  final String id, conversationId, kind, body;
  final UserRef? sender;
  final List<Attachment> attachments;
  final int createdAt;
  final int? editedAt;
  final bool deleted;
  final List<Reaction> reactions;
  final ReplyPreview? replyTo;
  final bool forwarded;
  Message.fromJson(Json j)
    : id = j['id'],
      conversationId = j['conversation_id'],
      kind = j['kind'],
      body = j['body'] ?? '',
      sender = j['sender'] == null ? null : UserRef.fromJson(j['sender']),
      attachments = (j['attachments'] as List? ?? []).map((e) => Attachment.fromJson(e)).toList(),
      createdAt = _i(j['created_at']),
      editedAt = _io(j['edited_at']),
      deleted = j['deleted'] ?? false,
      reactions = (j['reactions'] as List? ?? []).map((e) => Reaction.fromJson(e)).toList(),
      replyTo = j['reply_to'] == null ? null : ReplyPreview.fromJson(j['reply_to']),
      forwarded = j['forwarded'] ?? false;
  bool get isSystem => kind == 'system';
}

/// The four reactions: like, haha, question, oh no.
const reactionEmojis = [('👍', 'Like'), ('😂', 'Haha'), ('🤔', 'Question'), ('🤦\u200d♂\ufe0f', 'Oh no')];

/// Short preview of the message being replied to.
class ReplyPreview {
  final String id, body;
  final UserRef? sender;
  final String? attachment;
  final bool deleted;
  ReplyPreview.fromJson(Json j)
    : id = j['id'],
      body = j['body'] ?? '',
      sender = j['sender'] == null ? null : UserRef.fromJson(j['sender']),
      attachment = j['attachment'],
      deleted = j['deleted'] ?? false;
}

class Reaction {
  final String emoji;
  final UserRef user;
  Reaction.fromJson(Json j) : emoji = j['emoji'], user = UserRef.fromJson(j['user']);
}

class Conversation {
  final String id, kind, name;
  final UserRef? otherUser;
  final String? taskId;
  final Message? lastMessage;
  int unreadCount;
  bool muted;
  final bool isMember;
  final int memberCount, lastActivityAt;
  Conversation.fromJson(Json j)
    : id = j['id'],
      kind = j['kind'],
      name = j['name'] ?? '',
      otherUser = j['other_user'] == null ? null : UserRef.fromJson(j['other_user']),
      taskId = j['task_id'],
      lastMessage = j['last_message'] == null ? null : Message.fromJson(j['last_message']),
      unreadCount = _i(j['unread_count']),
      muted = j['muted'] ?? false,
      isMember = j['is_member'] ?? true,
      memberCount = _i(j['member_count']),
      lastActivityAt = _i(j['last_activity_at']);
}

class Member {
  final UserRef user;
  final bool isAdmin;
  int lastReadAt;
  final int joinedAt;
  Member.fromJson(Json j)
    : user = UserRef.fromJson(j['user']),
      isAdmin = j['is_admin'] ?? false,
      lastReadAt = _i(j['last_read_at']),
      joinedAt = _i(j['joined_at']);
}

class ConversationDetail extends Conversation {
  final List<Member> members;
  final bool canManage;
  ConversationDetail.fromJson(super.j)
    : members = (j['members'] as List? ?? []).map((e) => Member.fromJson(e)).toList(),
      canManage = j['can_manage'] ?? false,
      super.fromJson();
}

class AppNotification {
  final String id, kind, title, body;
  final Map<String, dynamic> data;
  int? readAt;
  final int createdAt;
  AppNotification.fromJson(Json j)
    : id = j['id'],
      kind = j['kind'],
      title = j['title'],
      body = j['body'],
      data = Map<String, dynamic>.from(j['data'] ?? {}),
      readAt = _io(j['read_at']),
      createdAt = _i(j['created_at']);
}

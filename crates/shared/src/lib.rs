//! Types shared between the PrimeProjects24 server and the Rust desktop app.
//! All timestamps are Unix epoch milliseconds (UTC).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ---------------------------------------------------------------- Roles

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    SuperAdmin,
    Admin,
    Manager,
    Member,
}

impl Role {
    pub fn rank(self) -> u8 {
        match self {
            Role::SuperAdmin => 4,
            Role::Admin => 3,
            Role::Manager => 2,
            Role::Member => 1,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Role::SuperAdmin => "super_admin",
            Role::Admin => "admin",
            Role::Manager => "manager",
            Role::Member => "member",
        }
    }
    pub fn parse(s: &str) -> Option<Role> {
        Some(match s {
            "super_admin" => Role::SuperAdmin,
            "admin" => Role::Admin,
            "manager" => Role::Manager,
            "member" => Role::Member,
            _ => return None,
        })
    }
    /// Can create users and change roles / active flags.
    pub fn can_manage_users(self) -> bool {
        self.rank() >= Role::Admin.rank()
    }
    /// Can this role give `target` role to someone?
    pub fn can_assign_role(self, target: Role) -> bool {
        match self {
            Role::SuperAdmin => true,
            Role::Admin => target != Role::SuperAdmin,
            _ => false,
        }
    }
    /// Can this role edit / deactivate a user currently holding `target`?
    pub fn can_modify_user(self, target: Role) -> bool {
        self == Role::SuperAdmin || (self.can_manage_users() && target.rank() < self.rank())
    }
    /// Can this role trigger a password reset (new emailed OTP) for `target`?
    pub fn can_reset_password_of(self, target: Role) -> bool {
        self == Role::SuperAdmin
            || (self.rank() >= Role::Manager.rank() && target.rank() < self.rank())
    }
    /// Sees every task in the system, not only their own.
    pub fn sees_all_tasks(self) -> bool {
        self.rank() >= Role::Admin.rank()
    }
}

// ---------------------------------------------------------------- Tasks

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Ongoing,
    Overdue,
    Completed,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Pending => "pending",
            TaskStatus::Ongoing => "ongoing",
            TaskStatus::Overdue => "overdue",
            TaskStatus::Completed => "completed",
        }
    }
    pub fn parse(s: &str) -> Option<TaskStatus> {
        Some(match s {
            "pending" => TaskStatus::Pending,
            "ongoing" => TaskStatus::Ongoing,
            "overdue" => TaskStatus::Overdue,
            "completed" => TaskStatus::Completed,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Pending => "Pending",
            TaskStatus::Ongoing => "Ongoing",
            TaskStatus::Overdue => "Overdue",
            TaskStatus::Completed => "Completed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    Normal,
    High,
    Urgent,
}

impl Priority {
    pub fn as_str(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Normal => "normal",
            Priority::High => "high",
            Priority::Urgent => "urgent",
        }
    }
    pub fn parse(s: &str) -> Option<Priority> {
        Some(match s {
            "low" => Priority::Low,
            "normal" => Priority::Normal,
            "high" => Priority::High,
            "urgent" => Priority::Urgent,
            _ => return None,
        })
    }
}

/// Minimum length of the mandatory reason when completing an overdue task.
pub const MIN_OVERDUE_REASON_LEN: usize = 5;

// ---------------------------------------------------------------- DTOs: auth & users

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDto {
    pub id: String,
    pub email: String,
    pub full_name: String,
    pub role: Role,
    pub is_active: bool,
    pub must_change_password: bool,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
    /// Self-registered and waiting for an administrator to approve.
    #[serde(default)]
    pub pending_approval: bool,
    /// "admin" (created by an administrator) or "self" (signed up).
    #[serde(default)]
    pub registered_via: String,
    /// Effective task authorities (always true for admins).
    #[serde(default)]
    pub can_create_tasks: bool,
    #[serde(default)]
    pub can_delete_tasks: bool,
    /// Profile picture version (`GET /api/users/{id}/avatar?v=…`); None = no picture.
    #[serde(default)]
    pub avatar_version: Option<i64>,
    /// Has an app open right now.
    #[serde(default)]
    pub online: bool,
    /// When the user's apps were last connected.
    #[serde(default)]
    pub last_seen_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    /// Access token lifetime in seconds.
    pub expires_in: i64,
    pub user: UserDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResetPasswordRequest {
    pub email: String,
    pub code: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateUserRequest {
    pub email: String,
    pub full_name: String,
    pub role: Role,
    /// Default: true for Managers and above, false for Members.
    #[serde(default)]
    pub can_create_tasks: Option<bool>,
    #[serde(default)]
    pub can_delete_tasks: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateUserRequest {
    pub full_name: Option<String>,
    pub role: Option<Role>,
    pub is_active: Option<bool>,
    pub can_create_tasks: Option<bool>,
    pub can_delete_tasks: Option<bool>,
}

/// Step 1 of self-registration: emails a 6-digit code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub full_name: String,
}

/// Step 2: the code from the email plus the password the user chooses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterVerifyRequest {
    pub email: String,
    pub code: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterResult {
    /// "active" (signed in, `tokens` set) or "pending_approval".
    pub status: String,
    pub message: String,
    pub tokens: Option<TokenResponse>,
}

/// `GET /api/public-config` (no sign-in needed).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicConfig {
    /// "off", "approval" or "open".
    pub signup_mode: String,
    /// Empty = any domain.
    pub allowed_email_domains: Vec<String>,
}

// ---------------------------------------------------------------- DTOs: tasks

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRef {
    pub id: String,
    pub full_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSummary {
    pub id: String,
    pub title: String,
    pub priority: Priority,
    pub status: TaskStatus,
    pub deadline: i64,
    pub created_by: UserRef,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
    pub assignees: Vec<UserRef>,
    pub watcher_count: i64,
    /// Checklist progress: ticked items / all items (0 / 0 = no checklist).
    #[serde(default)]
    pub checklist_done: i64,
    #[serde(default)]
    pub checklist_total: i64,
}

pub const MAX_CHECKLIST_ITEMS: usize = 100;
pub const MAX_CHECKLIST_TEXT: usize = 500;

/// One line of a task's checklist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    /// Who ticked it, and when (`None` while it isn't ticked).
    pub done_by: Option<UserRef>,
    pub done_at: Option<i64>,
}

/// Checklist line sent when editing a task: with `id` = keep/rename that item, without = new item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistItemInput {
    pub id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TickRequest {
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusChange {
    pub id: String,
    pub from_status: Option<TaskStatus>,
    pub to_status: TaskStatus,
    /// `None` when the change was made by the system (e.g. overdue scheduler).
    pub changed_by: Option<UserRef>,
    pub reason: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskDetail {
    #[serde(flatten)]
    pub summary: TaskSummary,
    pub description: String,
    pub watchers: Vec<UserRef>,
    pub completed_by: Option<UserRef>,
    pub overdue_reason: Option<String>,
    pub conversation_id: String,
    #[serde(default)]
    pub checklist: Vec<ChecklistItem>,
    /// Files attached to the task (they also appear in the task chat).
    pub attachments: Vec<AttachmentDto>,
    pub history: Vec<StatusChange>,
    /// What the requesting user may do with this task.
    pub can_edit: bool,
    pub can_change_status: bool,
    #[serde(default)]
    pub can_delete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaskRequest {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub priority: Option<Priority>,
    pub deadline: i64,
    pub assignee_ids: Vec<String>,
    #[serde(default)]
    pub watcher_ids: Vec<String>,
    /// Checklist lines in order; blank lines are skipped.
    #[serde(default)]
    pub checklist: Vec<String>,
    /// Files uploaded with `POST /api/files` to attach right away.
    #[serde(default)]
    pub attachment_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateTaskRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<Priority>,
    pub deadline: Option<i64>,
    /// The whole checklist in its new order. Items left out are removed; left out entirely = unchanged.
    pub checklist: Option<Vec<ChecklistItemInput>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetUsersRequest {
    pub user_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeStatusRequest {
    pub status: TaskStatus,
    /// Mandatory when completing a task that is currently Overdue.
    pub reason: Option<String>,
}

// ---------------------------------------------------------------- DTOs: notifications

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    /// e.g. {"task_id": "..."} — used by apps to open the right screen.
    pub data: BTreeMap<String, String>,
    pub read_at: Option<i64>,
    pub created_at: i64,
}

// ---------------------------------------------------------------- DTOs: files

/// Maximum size of a single uploaded file (100 MB).
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Files larger than this (20 MB) are deleted automatically after `LARGE_FILE_KEEP_DAYS`.
pub const LARGE_FILE_BYTES: u64 = 20 * 1024 * 1024;
pub const LARGE_FILE_KEEP_DAYS: i64 = 30;
/// Uploaders and chat members are warned this many days before deletion.
pub const LARGE_FILE_WARN_DAYS_BEFORE: i64 = 7;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentDto {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub uploader: UserRef,
    pub created_at: i64,
    /// Set for files larger than 20 MB: when the file will be deleted.
    pub expires_at: Option<i64>,
    /// True once the file has been deleted (only the name and size remain).
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachFilesRequest {
    pub attachment_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterDeviceRequest {
    /// "android" or "ios"
    pub platform: String,
    pub token: String,
}

// ---------------------------------------------------------------- DTOs: chat

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Main,
    Group,
    Direct,
    Task,
}

impl ConversationKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "main" => Self::Main,
            "group" => Self::Group,
            "direct" => Self::Direct,
            "task" => Self::Task,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Text,
    System,
    File,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDto {
    pub id: String,
    pub conversation_id: String,
    pub kind: MessageKind,
    /// `None` for system messages.
    pub sender: Option<UserRef>,
    /// Empty when the message was deleted.
    pub body: String,
    pub attachments: Vec<AttachmentDto>,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub deleted: bool,
    /// Emoji reactions, oldest first (one per person).
    #[serde(default)]
    pub reactions: Vec<ReactionDto>,
    /// The message this one replies to (a short preview).
    #[serde(default)]
    pub reply_to: Option<ReplyPreview>,
    /// Forwarded from another chat (shown as "Forwarded").
    #[serde(default)]
    pub forwarded: bool,
}

#[derive(Debug, Deserialize)]
pub struct ForwardRequest {
    /// Chats to forward to (at most 20).
    pub conversation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplyPreview {
    pub id: String,
    pub sender: Option<UserRef>,
    /// Up to 160 characters (mentions kept as `@[Name](id)`); empty for files or deleted messages.
    pub body: String,
    /// File name when the quoted message is a file.
    pub attachment: Option<String>,
    pub deleted: bool,
}

/// The reactions people can pick: like, haha, question, oh no.
pub const REACTION_EMOJIS: [&str; 4] = ["👍", "😂", "🤔", "🤦\u{200d}♂\u{fe0f}"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactionDto {
    pub emoji: String,
    pub user: UserRef,
}

#[derive(Debug, Deserialize)]
pub struct ReactRequest {
    pub emoji: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub kind: ConversationKind,
    /// Group/main/task name, or the other person's name for direct chats.
    pub name: String,
    /// Direct chats: the other person.
    pub other_user: Option<UserRef>,
    /// Task chats: the task.
    pub task_id: Option<String>,
    pub last_message: Option<MessageDto>,
    pub unread_count: i64,
    pub muted: bool,
    pub is_member: bool,
    pub member_count: i64,
    /// Time of the last message (or creation), for sorting.
    pub last_activity_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberDto {
    pub user: UserRef,
    pub is_admin: bool,
    /// Everything up to this time has been seen by this member.
    pub last_read_at: i64,
    /// Messages sent before this weren't meant for them (not counted in "seen by").
    #[serde(default)]
    pub joined_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeenBy {
    pub user: UserRef,
    /// When they first saw the message.
    pub seen_at: i64,
}

/// `GET /api/messages/{id}/receipts` — who has seen a message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageReceipts {
    pub message_id: String,
    pub seen: Vec<SeenBy>,
    pub not_seen: Vec<UserRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationDetail {
    #[serde(flatten)]
    pub summary: ConversationSummary,
    pub members: Vec<MemberDto>,
    /// Group chats: may rename and add/remove members.
    pub can_manage: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGroupRequest {
    pub name: String,
    pub member_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenDirectRequest {
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameRequest {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MuteRequest {
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    #[serde(default)]
    pub body: String,
    /// Ids returned by `POST /api/files`.
    #[serde(default)]
    pub attachment_ids: Vec<String>,
    /// Reply to this message (same chat).
    #[serde(default)]
    pub reply_to_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditMessageRequest {
    pub body: String,
}

// ---------------------------------------------------------------- real-time events

/// Events pushed by the server over the WebSocket (`GET /api/ws?token=…`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Hello {
        user_id: String,
    },
    Pong,
    /// A new message in a conversation you belong to. Apps show a desktop/mobile
    /// notification unless the sender is you, the chat is muted, or it is open.
    MessageNew {
        message: MessageDto,
        muted: bool,
    },
    MessageUpdated {
        message: MessageDto,
    },
    /// Conversation list, name or members changed — refetch it.
    ConversationUpdated {
        conversation_id: String,
    },
    /// You were removed from (or left) a conversation.
    ConversationRemoved {
        conversation_id: String,
    },
    /// Someone read a conversation up to `last_read_at`.
    Read {
        conversation_id: String,
        user_id: String,
        last_read_at: i64,
    },
    Typing {
        conversation_id: String,
        user: UserRef,
    },
    /// A task you are involved in changed — refetch it.
    TaskUpdated {
        task_id: String,
    },
    /// A stored notification (task assigned, status change, file expiry…).
    NotificationNew {
        notification: NotificationDto,
    },
    /// Your role or task permissions changed — reload your profile (`GET /api/me`).
    AccountUpdated,
    /// The sign-in QR code you showed was just used to sign in on a phone.
    QrLoginUsed,
    /// Someone joined, was approved/removed, or a name/role/active state changed —
    /// reload the user list (`GET /api/users`).
    UsersChanged,
    /// Someone came online (opened an app) or went offline (`last_seen_at` = now).
    Presence {
        user_id: String,
        online: bool,
        last_seen_at: Option<i64>,
    },
    /// A newer app build was published — offer the download.
    AppUpdate {
        build: i64,
        version: String,
        download_url: String,
    },
}

/// Events sent by apps over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientEvent {
    Ping,
    Typing { conversation_id: String },
}

// ---------------------------------------------------------------- mentions

/// Mentions are stored in message and task text as `@[Full Name](user-id)`; apps show them as
/// clickable names. Returns (start, end, name, user_id) for each well-formed mention.
pub fn find_mentions(text: &str) -> Vec<(usize, usize, &str, &str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(rel) = text[i..].find("@[") {
        let start = i + rel;
        let after = start + 2;
        let found = text[after..].find("](").and_then(|close| {
            let name = &text[after..after + close];
            let id_start = after + close + 2;
            let id_end = id_start + text[id_start..].find(')')?;
            let id = &text[id_start..id_end];
            let ok_name = !name.is_empty() && name.len() <= 120 && !name.contains(['[', ']', '\n']);
            let ok_id = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            (ok_name && ok_id).then_some((start, id_end + 1, name, id))
        });
        match found {
            Some(m) => {
                i = m.1;
                out.push(m);
            }
            None => i = after,
        }
    }
    out
}

/// User ids mentioned in `text` (each once, in order).
pub fn mention_ids(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (_, _, _, id) in find_mentions(text) {
        if !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// `text` with mentions written as plain `@Full Name` (for notifications and previews).
pub fn plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (s, e, name, _) in find_mentions(text) {
        out.push_str(&text[last..s]);
        out.push('@');
        out.push_str(name);
        last = e;
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod mention_tests {
    use super::*;

    #[test]
    fn parses_mentions() {
        let t = "Hi @[Kasun Silva](ab-12) and @[Nimal](cd34), not @[bad] or @[x](no spaces!) — @[Kasun Silva](ab-12)";
        assert_eq!(mention_ids(t), vec!["ab-12", "cd34"]);
        assert_eq!(plain_text(t), "Hi @Kasun Silva and @Nimal, not @[bad] or @[x](no spaces!) — @Kasun Silva");
        assert_eq!(plain_text("no mentions"), "no mentions");
        assert!(find_mentions("@[").is_empty() && find_mentions("@[a](").is_empty());
    }
}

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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateTaskRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<Priority>,
    pub deadline: Option<i64>,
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
}

/// Events sent by apps over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientEvent {
    Ping,
    Typing { conversation_id: String },
}

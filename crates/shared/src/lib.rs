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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateUserRequest {
    pub full_name: Option<String>,
    pub role: Option<Role>,
    pub is_active: Option<bool>,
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
    pub history: Vec<StatusChange>,
    /// What the requesting user may do with this task.
    pub can_edit: bool,
    pub can_change_status: bool,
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

# PrimeProjects24 API (v0.1)

Base URL: `https://<server>/api`. JSON in and out. Timestamps are Unix epoch **milliseconds** (UTC).
Errors: `{"error": "bad_request|unauthorized|forbidden|not_found|conflict|internal", "message": "…"}`.

Authenticated calls send `Authorization: Bearer <access_token>`. Access tokens last 15 min; get a
new pair with `/auth/refresh` (refresh tokens rotate — each can be used once).
While `must_change_password` is true, only `/me`, `/auth/change-password` and `/auth/logout-all` work.

## Auth
| Method | Path | Body | Notes |
|---|---|---|---|
| POST | `/auth/login` | `{email, password}` | → `{access_token, refresh_token, expires_in, user}` |
| POST | `/auth/refresh` | `{refresh_token}` | → new token pair |
| POST | `/auth/logout` | `{refresh_token}` | |
| POST | `/auth/logout-all` | – | signs out every device |
| POST | `/auth/change-password` | `{current_password, new_password}` | also used for the first-login OTP change; → new token pair |
| POST | `/auth/forgot-password` | `{email}` | emails a 6-digit code |
| POST | `/auth/reset-password` | `{email, code, new_password}` | |
| GET | `/me` | – | current user |

Password rule: ≥ 8 characters with at least one letter and one number.

## Users
| Method | Path | Who | Notes |
|---|---|---|---|
| GET | `/users` | everyone | user directory |
| GET | `/users/{id}` | everyone | |
| POST | `/users` | Admin+ | `{email, full_name, role}` → `{user, email_sent}`; OTP emailed |
| PATCH | `/users/{id}` | Admin+ (or self for `full_name`) | `{full_name?, role?, is_active?}` |
| POST | `/users/{id}/reset-password` | higher role than target (Manager+) | new OTP emailed, sessions revoked |

Roles: `super_admin`, `admin`, `manager`, `member`.

## Tasks
| Method | Path | Who | Body / query |
|---|---|---|---|
| GET | `/tasks` | everyone | `?scope=mine\|assigned\|watching\|created\|all&status=&q=` (`all` = Admin+) |
| POST | `/tasks` | Manager+ | `{title, description?, priority?, deadline, assignee_ids[], watcher_ids[]?}` |
| GET | `/tasks/{id}` | involved users, Admin+ | full detail incl. history, `can_edit`, `can_change_status` |
| PATCH | `/tasks/{id}` | creator, Admin+ | `{title?, description?, priority?, deadline?}` |
| PUT | `/tasks/{id}/assignees` | creator, Admin+ | `{user_ids[]}` (≥ 1) |
| PUT | `/tasks/{id}/watchers` | creator, Admin+ | `{user_ids[]}` — "visibility users" |
| POST | `/tasks/{id}/status` | assignees, creator, Admin+ | `{status, reason?}` — `reason` required when completing an Overdue task |
| DELETE | `/tasks/{id}` | creator, Admin+ | |

Status values: `pending`, `ongoing`, `overdue` (set by the server only), `completed`.
Priority values: `low`, `normal`, `high`, `urgent`.

## Notifications
| Method | Path | Notes |
|---|---|---|
| GET | `/notifications` | `?unread_only=true&limit=50&before=<ms>` |
| GET | `/notifications/unread-count` | `{unread}` |
| POST | `/notifications/{id}/read` | |
| POST | `/notifications/read-all` | |

Kinds so far: `task_assigned`, `task_visibility`, `task_status`, `task_updated`. `data.task_id` says which task to open.

# PrimeProjects24 API (v0.5)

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

**Sign-in limits:** 5 failed sign-ins for one email, or 30 from one IP address, within 15 minutes lock sign-in for 15 minutes → `429 {"error":"too_many_attempts", "message":"Too many failed sign-in attempts. Please wait N minutes…"}`. A successful sign-in clears the email's counter. Behind a proxy the client IP is taken from `X-Forwarded-For`.

## Sign in on a phone by QR code
| Method | Path | Body | Notes |
|---|---|---|---|
| POST | `/auth/qr` | `{server}` (signed in, desktop) | → `{url, svg, expires_at}`: single-use code, 2 minutes. `url` = `primeprojects24://login?server=…&token=…` |
| POST | `/auth/qr/redeem` | `{token}` (phone) | → token pair, like `/auth/login`. The desktop gets a `qr_login_used` event |

## Self-registration
| Method | Path | Body | Notes |
|---|---|---|---|
| GET | `/public-config` | – | no sign-in: `{signup_mode: "off"\|"approval"\|"open", allowed_email_domains[]}` |
| POST | `/auth/register` | `{email, full_name}` | emails a 6-digit code (30 min). Same answer whether or not the email exists |
| POST | `/auth/register/verify` | `{email, code, password}` | → `{status: "active", tokens}` (open mode) or `{status: "pending_approval"}` |

Pending accounts can't sign in (403 "waiting for an administrator"). Admins are notified (`user_signup`).
Settings: `SIGNUP_MODE` (default `approval`), `ALLOWED_EMAIL_DOMAINS` (e.g. `prime.lk`).

## Users
| Method | Path | Who | Notes |
|---|---|---|---|
| GET | `/users` | everyone | user directory |
| GET | `/users/{id}` | everyone | |
| POST | `/users` | Admin+ | `{email, full_name, role}` → `{user, email_sent}`; OTP emailed |
| PATCH | `/users/{id}` | Admin+ (or self for `full_name`) | `{full_name?, role?, is_active?}` |
| POST | `/users/{id}/reset-password` | higher role than target (Manager+) | new OTP emailed, sessions revoked |
| POST | `/users/{id}/approve` | Admin+ | approve a self-registered account (emails the user) |
| POST | `/users/{id}/reject` | Admin+ | remove a pending sign-up (emails the user) |

`POST /users` and `PATCH /users/{id}` also take `can_create_tasks` and `can_delete_tasks` (Admin+).
Defaults: Managers both on, Members both off; changing the role resets them to the role's defaults.
Admins and Super Admins always have both. `can_delete_tasks` = may delete tasks **they created**.
Users carry `pending_approval`, `registered_via` (`admin`/`self`), `can_create_tasks`, `can_delete_tasks`.
`GET /users` lists pending sign-ups only for admins.

Roles: `super_admin`, `admin`, `manager`, `member`.

## Tasks
| Method | Path | Who | Body / query |
|---|---|---|---|
| GET | `/tasks` | everyone | `?scope=mine\|assigned\|watching\|created\|all&status=&q=` (`all` = Admin+) |
| POST | `/tasks` | users with `can_create_tasks` | `{title, description?, priority?, deadline, assignee_ids[], watcher_ids[]?}` |
| GET | `/tasks/{id}` | involved users, Admin+ | full detail incl. history, `can_edit`, `can_change_status` |
| PATCH | `/tasks/{id}` | creator, Admin+ | `{title?, description?, priority?, deadline?}` |
| PUT | `/tasks/{id}/assignees` | creator, Admin+ | `{user_ids[]}` (≥ 1) |
| PUT | `/tasks/{id}/watchers` | creator, Admin+ | `{user_ids[]}` — "visibility users" |
| POST | `/tasks/{id}/status` | assignees, creator, Admin+ | `{status, reason?}` — `reason` required when completing an Overdue task |
| DELETE | `/tasks/{id}` | Admin+, or the creator with `can_delete_tasks` | detail has `can_delete` |
| POST | `/tasks/{id}/attachments` | assignees, creator, Admin+ | `{attachment_ids[]}` — files also appear in the task chat |
| DELETE | `/tasks/{id}/attachments/{attachment_id}` | uploader, creator, Admin+ | file is deleted from the server |

`GET /tasks/{id}` includes `conversation_id` (the task chat) and `attachments`.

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

`file_expiry` — a file over 20 MB will be deleted in 7 days; `data` has `attachment_id`, `file_name`, `expires_at` and `conversation_id` or `task_id`. Sent to the uploader and the chat members / task people, with an email.

## Reports
`GET /reports/tasks` — accepts the header or `?token=` (so the export URLs can be opened directly).
Allowed from role `REPORT_MIN_ROLE` (default `manager`; see `/config` → `report_min_role`), else 403.
Admins report on all tasks; others on tasks they created, are assigned to or follow.

| Query | Meaning |
|---|---|
| `from`, `to` | `YYYY-MM-DD`, deadline range (inclusive, in `UTC_OFFSET` local time) |
| `user_id` | tasks assigned to this user |
| `creator_id` | tasks created by this user |
| `status` | `pending` \| `ongoing` \| `overdue` \| `completed` |
| `overdue_only` | `true`: tasks that are overdue now or were completed late |
| `format` | `json` (default) \| `csv` \| `xlsx` (sheets Summary, Tasks, People) |

JSON: `{generated_at, generated_by, scope, filters, summary{total, pending, ongoing, overdue, completed, completed_on_time,
completed_late, completion_rate, on_time_rate, avg_completion_hours}, people[{user_id, name, assigned, completed, on_time,
late, overdue_open, open}], tasks[{id, title, priority, status, created_by, assignees, created_at, deadline, completed_at,
completed_by, on_time, days_late, overdue_reason}]}`.

## Devices (mobile push)
| Method | Path | Body |
|---|---|---|
| POST | `/devices` | `{platform: "android"\|"ios", token}` — Firebase token, after sign-in |
| DELETE | `/devices` | same body — on sign-out |

## Files
| Method | Path | Notes |
|---|---|---|
| POST | `/files` | `multipart/form-data`, one field named `file`. Max **100 MB** (→ 413). Returns an attachment `{id, file_name, mime_type, size_bytes, uploader, created_at, expires_at, expired}` |
| GET | `/files/{id}` | Download. Accepts the header or `?token=<access_token>` (for `<img src>`). `?download=1` forces "save as". 410 if expired |
| GET | `/files/{id}/info` | Metadata only |

Upload first, then use the id in a message or task within 24 h (unused uploads are cleaned up).
Files over **20 MB** get `expires_at` = upload + 30 days and are deleted then (notification + email 7 days before; afterwards downloads return 410 and the attachment shows `expired: true`).
Who can download: the uploader, members of the chat the file was sent in, and anyone who can see the task it is attached to.

## Conversations & messages
Kinds: `main` (everyone), `group`, `direct` (1-to-1), `task` (one per task; members = creator, assignees, viewers).

| Method | Path | Who | Body / notes |
|---|---|---|---|
| GET | `/conversations` | everyone | your chats, newest activity first, with `unread_count`, `last_message`, `muted` |
| POST | `/conversations/group` | everyone | `{name, member_ids[]}` — creator becomes group admin |
| POST | `/conversations/direct` | everyone | `{user_id}` — opens or creates the 1-to-1 chat |
| GET | `/conversations/{id}` | members | detail with `members[]` and `can_manage` |
| PATCH | `/conversations/{id}` | group admins | `{name}` |
| POST | `/conversations/{id}/members` | group admins | `{user_ids[]}` |
| DELETE | `/conversations/{id}/members/{user_id}` | group admins, or yourself (leave) | |
| POST | `/conversations/{id}/read` | members | marks everything read (sends `read` event) |
| POST | `/conversations/{id}/mute` | members | `{muted}` |
| GET | `/conversations/{id}/messages` | members | `?before=<ms>&limit=50` — page, oldest first |
| POST | `/conversations/{id}/messages` | members | `{body, attachment_ids[]?}` (max 10,000 chars, 20 files) |
| PATCH | `/messages/{id}` | sender | `{body}` |
| DELETE | `/messages/{id}` | sender, Admin+ | its files are deleted from the server |
| GET | `/messages/{id}/receipts` | sender, Admin+ | `{seen: [{user, seen_at}], not_seen: [user]}` — only people who were in the chat when it was sent |

Read receipts: members in `GET /conversations/{id}` have `last_read_at` (everything up to then is seen) and
`joined_at`. Apps show ✓ (sent) / ✓✓ (seen by some) / blue ✓✓ (seen by everyone), updated live by `read` events.

Task chats are also readable by anyone who can see the task (e.g. admins). Admins cannot read direct or group chats they aren't in.

## Real-time: `GET /api/ws?token=<access_token>` (WebSocket)
Server → app (JSON, field `type`):

| type | fields | app should |
|---|---|---|
| `hello` | `user_id` | – |
| `message_new` | `message`, `muted` | add to chat; show a desktop notification unless it's yours, muted, or the chat is open |
| `message_updated` | `message` | replace (edited / deleted) |
| `conversation_updated` | `conversation_id` | refetch the chat list / detail |
| `conversation_removed` | `conversation_id` | drop it from the list |
| `read` | `conversation_id, user_id, last_read_at` | read receipts |
| `typing` | `conversation_id, user` | "… is typing" |
| `task_updated` | `task_id` | refetch the task |
| `notification_new` | `notification` | show a desktop notification; bump the badge |
| `account_updated` | – | your role/permissions changed: reload `/me` |
| `qr_login_used` | – | your sign-in QR code was just used on a phone |
| `pong` | – | reply to `ping` |

Phones connect with `?client=mobile`; while connected they get no push.

App → server: `{"type":"ping"}`, `{"type":"typing","conversation_id":"…"}`.
The server pings every 30 s. Reconnect with a fresh access token if the connection drops.

# PrimeProjects24 — Plan

Internal project-management tool for Prime (not a commercial product).

## Architecture

```
 Desktop app (Tauri 2: Windows, Ubuntu)      Mobile app (Flutter: Android, iOS-ready)
                 │      HTTPS REST + WebSocket       │
                 └───────────────┬───────────────────┘
                          Caddy (HTTPS)
                                 │
            PrimeProjects24 server (Rust / Axum, one binary)
            REST API · WebSocket hub · scheduler · SMTP email · FCM push
                    │                         │
             SQLite database          /data/files (server disk)
```

## Decisions (defaults — change any time)

| Topic | Decision |
|---|---|
| Mobile | Flutter, Android first, iOS-ready (FCM push) |
| Desktop | Tauri 2 — Windows installer + Ubuntu .deb/AppImage (built by GitHub Actions; Ubuntu 22.04+) |
| Multiple assignees | One shared status; any assignee or the creator moves it; Completed finishes it for all |
| Watcher "comments" | The task chat is the comment thread |
| Hosting | Linux server + Docker Compose; SMTP configured in `.env` |
| Roles | Super Admin, Admin, Manager, Member |
| Database | SQLite (WAL); can move to PostgreSQL later |

## Phases

| # | Scope | Status |
|---|---|---|
| 0 | Workspace, server skeleton, schema, config, Docker | ✅ done |
| 1 | Users & roles, emailed one-time passwords, forced change, forgot/admin reset | ✅ done |
| 2 | Tasks, assignees, viewers, status workflow, overdue scheduler + mandatory reason, history, notifications list | ✅ done |
| 3 | Chats (main, group, direct, task), WebSocket real-time, file upload/download ≤ 100 MB, live notifications | ✅ done |
| 4 | Desktop app (Tauri 2): all screens, tray, autostart, native notifications, maroon light/dark theme | ✅ done |
| 4b | Self-registration with email code + admin approval; per-user task create/delete permissions; read receipts (seen ticks, seen by whom & when) | ✅ done |
| 5 | Mobile app (Flutter) with all desktop features + FCM push; QR sign-in from desktop; sessions kept on both apps | ✅ done |
| 6 | > 20 MB file expiry (warning at day 23, delete at day 30), role-based task reports + CSV/Excel/PDF export, sign-in rate limits, Android release key | ✅ done |
| 7 | Docker Swarm deploy + app builds from the `deploy` branch (GitHub Actions), backups — see DEPLOYMENT.md | ✅ done |
| 8 (next) | Go live on the Prime server, real Firebase push check, user guide | |

## Notifications (target)

Sent for: new message in any chat you're in; task assigned to you; added as viewer;
any status change on a task you're assigned to or viewing; file-expiry warnings.
Desktop: WebSocket + native OS notification. Mobile: Firebase Cloud Messaging.

## Large-file expiry

Files > 20 MB in tasks or chats get `expires_at = upload + 30 days`. On day 23 the uploader
and chat members get a warning (in-app, push and email). On day 30 the file is deleted
from disk; the message shows "File expired" with name and size.

## Reports

Filters: deadline date range, assignee, creator, status, overdue only. Output: completion rate,
on-time vs overdue, overdue reasons, average completion time, per-user breakdown.
Who can run them: `REPORT_MIN_ROLE` and above (default Manager). Admins: all tasks. Others: tasks they created, are assigned to or follow.

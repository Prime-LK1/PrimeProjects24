# PrimeProjects24

Private project-management tool for Prime: tasks with deadlines, assignees and
viewers, task chats, company chats, file sharing and desktop/mobile notifications.

| Part | Tech | Status |
|---|---|---|
| Server (`crates/server`) | Rust · Axum · SQLite · files on server disk | Users, login, tasks, notifications ✅ — chat, files, push: next |
| Shared types (`crates/shared`) | Rust | ✅ |
| Desktop app (`desktop/`) | Tauri 2 (Windows, Ubuntu) | Phase 4 |
| Mobile app (`mobile/`) | Flutter (Android, iOS-ready) | Phase 5 |

See [docs/PLAN.md](docs/PLAN.md) for the full plan and [docs/API.md](docs/API.md) for the API.

## Run the server locally

Needs Rust (https://rustup.rs).

```sh
cp .env.example .env        # set JWT_SECRET and SUPER_ADMIN_EMAIL; leave SMTP_HOST empty
cargo run -p prime-server
```

On first start the Super Admin account is created. Without SMTP, every email
(including the one-time password) is written to `data/dev-mail/` — open the
newest file there to sign in.

Check it's up: http://localhost:8080/api/health

## Tests

```sh
cargo test
cargo build -p prime-server && python3 tests/api_test.py target/debug/prime-server
```

`tests/api_test.py` (needs `pip install requests`) starts a throwaway server and
runs 63 end-to-end checks covering accounts, password resets and the task workflow.

## Deploy (Linux server with Docker)

```sh
cp .env.example .env               # real values + SMTP settings
nano deploy/Caddyfile              # your domain name
docker compose -f deploy/docker-compose.yml up -d --build
```

Caddy provides HTTPS automatically. Back up nightly with `deploy/backup.sh`.

## Rules implemented so far

- **Roles:** Super Admin › Admin › Manager › Member.
  Admins create users and change roles (only a Super Admin can make another Super Admin).
  Managers and above can reset the password of lower roles.
- **Accounts are email-only:** new users and admin resets get an auto-generated
  one-time password by email (valid 24 h) and must choose their own password at
  first sign-in. "Forgot password" emails a 6-digit code (15 min, 5 attempts).
- **Tasks:** one or more assignees, optional viewers ("visibility users"), deadline, priority.
  Managers and above create tasks (`MEMBERS_CAN_CREATE_TASKS=true` lets members too).
- **Status:** Pending → Ongoing → Completed. The server marks unfinished tasks
  **Overdue** every minute once the deadline passes. Completing an Overdue task
  **requires a reason** (min. 5 characters). Extending the deadline takes a task out of Overdue.
  Only the creator or an admin can edit, reopen or delete a task.
- **Viewers** see the task, its chat and status history, and are notified of
  every status change, but cannot change the status.
- Every status change is kept in the task's history and posted in the task chat.

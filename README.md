# PrimeProjects24

Private project-management tool for Prime: tasks with deadlines, assignees and
viewers, task chats, company chats, file sharing, reports and desktop/mobile notifications.

## Downloads

Newest builds of the apps. Each push to the `deploy` branch rebuilds them, so these links always give the latest version
([all builds](../../releases)).

| Platform | Download |
|---|---|
| 🪟 Windows 10/11 — installer | [PrimeProjects24-Setup.exe](../../releases/latest/download/PrimeProjects24-Setup.exe) |
| 🪟 Windows — MSI (for IT / group policy) | [PrimeProjects24-Setup.msi](../../releases/latest/download/PrimeProjects24-Setup.msi) |
| 🍎 macOS (Apple Silicon & Intel) | [PrimeProjects24-mac.dmg](../../releases/latest/download/PrimeProjects24-mac.dmg) |
| 🐧 Ubuntu 22.04+ / Debian | [PrimeProjects24-linux-amd64.deb](../../releases/latest/download/PrimeProjects24-linux-amd64.deb) |
| 🐧 Any Linux (portable) | [PrimeProjects24-linux-x86_64.AppImage](../../releases/latest/download/PrimeProjects24-linux-x86_64.AppImage) |
| 🤖 Android — all phones | [PrimeProjects24-android.apk](../../releases/latest/download/PrimeProjects24-android.apk) |
| 🤖 Android — 64-bit phones (smaller) | [PrimeProjects24-android-arm64.apk](../../releases/latest/download/PrimeProjects24-android-arm64.apk) |

Android: allow "Install unknown apps" for your browser or file manager the first time.
Ubuntu: `sudo apt install ./PrimeProjects24-linux-amd64.deb`.
Mac: open the `.dmg`, drag PrimeProjects24 to Applications. The app isn't signed by Apple yet, so the first time
macOS says it "can't be opened" or "is damaged": open Terminal and run
`xattr -cr /Applications/PrimeProjects24.app`, then open the app again (only needed once per install/update).
The apps already know the server address (built in from the `APP_SERVER_URL` secret), so just sign in or
tap **Create an account**. On a phone you can also tap **Scan QR from desktop** and scan the code under
*Settings → Sign in on your phone* in the desktop app.

The repository is private, so these links work for people signed in to GitHub with access to it.
To hand the apps to others, download the files from the release and share them (or host them on the server).

## Parts

| Part | Tech | Status |
|---|---|---|
| Server (`crates/server`) | Rust · Axum · SQLite · files on server disk | ✅ users, tasks, chats, files, real-time, push, file expiry, reports |
| Shared types (`crates/shared`) | Rust | ✅ |
| Desktop app (`desktop/`) | Tauri 2 (Windows, macOS, Ubuntu) — see [desktop/README.md](desktop/README.md) | ✅ |
| Mobile app (`mobile/`) | Flutter (Android, iOS-ready) — see [mobile/README.md](mobile/README.md) | ✅ |
| Deployment | Docker Swarm, GitHub Actions — see [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) | ✅ |

**Testing on Windows: see [TESTING.md](TESTING.md)** — double-click `run-server.cmd`, then `run-desktop.cmd`.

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
python3 tests/mobile_ui_test.py     # mobile app end-to-end (Flutter Linux build)
```

`tests/ui_smoke.py` clicks through the desktop screens in Chrome against a demo server
(needs `pip install playwright`).

`tests/api_test.py` (needs `pip install requests`) starts a throwaway server and
runs 190 end-to-end checks covering accounts, password resets, tasks, chats, real-time
events and files.
Also needs `pip install websocket-client`.

## Deploy

Push to the **`deploy`** branch: GitHub Actions tests the server, builds its Docker image,
deploys it to Docker Swarm, and builds the desktop and Android apps into a new release
(the Downloads links above). One-time setup and the list of GitHub secrets:
**[docs/DEPLOYMENT.md](docs/DEPLOYMENT.md)**.

Single server without Swarm (includes Caddy for HTTPS): `docker compose -f deploy/docker-compose.yml up -d --build`.

## Rules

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
- **Chats:** main chat (everyone), group chats (anyone can create; group admins manage
  members), direct chats with any user, and a chat per task (creator, assignees, viewers).
  Unread counts, read receipts, typing, mute, edit/delete own messages.
- **Files:** any type, up to 100 MB each, in chats and on tasks; stored on the server disk.
  Files over 20 MB are deleted 30 days after upload; the uploader and the people in that chat or
  task get a notification and an email 7 days before.
- **Self-registration:** "Create an account" on the sign-in screen → 6-digit email code →
  choose a password → an administrator approves (`SIGNUP_MODE`, `ALLOWED_EMAIL_DOMAINS`).
- **Task permissions:** administrators decide per user who may create tasks and who may delete
  the tasks they created (Users page). Admins always can.
- **Read receipts:** ✓ sent, ✓✓ seen; "Seen by …" under your last message; "Message info" lists
  who saw each message and when, and who hasn't yet.
- **Real-time:** apps connect to `/api/ws` and receive new messages, task changes and
  notifications instantly (the desktop app turns these into native notifications).
- **Notifications on phones:** Firebase push for messages, assignments and status changes when the
  app is closed (`FCM_SERVICE_ACCOUNT_FILE`).
- **Sessions:** both apps stay signed in (30-day sliding refresh token). Phones can sign in by
  scanning a single-use QR code (valid 2 minutes) from the desktop app.
- **Reports:** task reports by date range, person, creator and status — summary, on-time rate,
  per-person table, task list; export to Excel/CSV, print/PDF on desktop, share on phones.
  Who can run them: `REPORT_MIN_ROLE` (default Manager). Admins report on all tasks, others on
  tasks they created, are assigned to or follow.
- **Sign-in protection:** 5 wrong passwords for one email (or 30 from one address) lock sign-in
  for 15 minutes.

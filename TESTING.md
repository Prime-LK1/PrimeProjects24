# Testing PrimeProjects24 on your Windows PC

Everything runs on your own computer: the server on `http://localhost:8080` and the
desktop app connecting to it. All the `.cmd` files are in the project folder, so
just double-click them.

## 1. One-time setup (about 15 minutes)

1. **Rust:** download and run `rustup-init.exe` from https://rustup.rs and accept the
   defaults. If it offers to install the *Visual Studio C++ Build Tools*, say yes.
   (Or install them yourself from https://visualstudio.microsoft.com/visual-cpp-build-tools/
   and tick **"Desktop development with C++"**.)
2. **Node.js:** install the **LTS** version from https://nodejs.org. It's only needed for the desktop app.
3. Double-click **`check-setup.cmd`**. Everything should say `[OK]`.
   (After installing something, close and reopen the window so it's picked up.)

## 2. Settings file (`.env`)

You already have a `.env` in the project folder. For local testing, check these lines:

```
JWT_SECRET=<a long random string, at least 32 characters>
SUPER_ADMIN_EMAIL=<your own email: this becomes the first Super Admin>
SUPER_ADMIN_NAME=<your name>
PUBLIC_URL=http://localhost:8080
SMTP_PASSWORD="<your Gmail app password, in double quotes because it has spaces>"
```

**Emails while testing.** There are two ways to run the server:

| Script | Emails |
|---|---|
| `run-server.cmd` | Really sent through Gmail (pela.eng.it@gmail.com) |
| `run-server-devmail.cmd` | **Not** sent. Written to `data\dev-mail\`. Open them with `show-dev-mail.cmd` |

Use dev mail when you create test users with made-up addresses like `kasun@test.lk`.

## 3. Start the server

Double-click **`run-server.cmd`** (or `run-server-devmail.cmd`).

- The first start compiles for a few minutes. It's ready when the window shows
  `PrimeProjects24 server listening on 0.0.0.0:8080`.
- Check it at http://localhost:8080/api/health. You should see `{"status":"ok",...}`.
- On the very first start, the **Super Admin** account is created and a one-time password
  is emailed to `SUPER_ADMIN_EMAIL` (or put in `data\dev-mail\` in dev mail mode).
- If Windows Firewall asks, allow **Private networks** (only needed for other PCs, see step 6).

Leave this window open while testing.

## 4. Start the desktop app

Double-click **`run-desktop.cmd`**. The first build takes 5–10 minutes; after that it opens quickly.

1. Sign in with `SUPER_ADMIN_EMAIL` and the one-time password from the email.
2. Choose your own password.
3. Go to **Users → Add user** to create a few test users (Manager and Members). Each gets
   their own one-time password by email (or in `data\dev-mail\`).

Closing the window keeps the app running in the **system tray** (near the clock), so pop-up
notifications still arrive. Quit from the tray icon's menu, or press Ctrl+C in the
`run-desktop.cmd` window.

## 5. Test with several users at once

The desktop app runs only once per PC, so sign in as other users in a browser:

- Double-click **`run-ui-in-browser.cmd`**. The same screens open at http://localhost:5500.
- Use a **private / incognito** window for a third user.

Things to try:

- As a Manager: create a task for two Members, with a third person as **viewer**.
- As a Member: start the task, chat in the task chat, attach files.
- Watch the **desktop pop-ups** in the desktop app when the browser user sends messages
  or changes a task's status.
- Create a task with a deadline 2 minutes away and wait. It turns **Overdue** within a
  minute of the deadline. Completing it then asks for a **reason**.
- Main chat, group chats, direct chats, files up to 100 MB, light/dark (moon button).
- Sign out, use **Forgot password** to get a 6-digit code by email.
- Sign out and click **Create an account**: sign up with an email, enter the code, choose a password.
  As Super Admin, approve it on the **Users** page (it appears under *Waiting for approval*).
  Only addresses in `ALLOWED_EMAIL_DOMAINS` may sign up (empty = any).
- On the Users page, tick/untick **Create tasks** / **Delete tasks** for a Member and check the
  *New task* button and *Delete task* menu appear or disappear in their app right away.
- In a chat, your messages show ✓ (sent) and ✓✓ (seen; blue when everyone has seen it).
  Click the ticks or "Seen by …" for who saw it and when.

## 6. Optional: test from other PCs on your network

The server listens on the whole network. Find your PC's IP address (`ipconfig`, look for
*IPv4 Address*, e.g. `192.168.1.25`). The apps have the server address built in, so for another PC
build the desktop app with `build-desktop-installer.cmd` and enter `http://192.168.1.25:8080` when it asks.
Windows Firewall must allow the server on Private networks.

## 7. The mobile app

1. Install `dist\PrimeProjects24-android.apk` on an Android phone (copy it over, open it, allow installing).
2. The phone must be on the same Wi-Fi as this PC and reach the server at the PC's IP address (step 6).
   Build the APK with `build-mobile-apk.cmd` and enter that address (e.g. `http://192.168.1.25:8080`)
   when it asks. Windows Firewall must allow the server on Private networks.
3. Desktop app → **Settings → Sign in on your phone** → on the phone tap **Scan QR from desktop**
   and point it at the code. (Or sign in with email and password.)
4. Background notifications on the phone need Firebase — see `mobile/README.md`.

## All the scripts

| File | What it does |
|---|---|
| `check-setup.cmd` | Checks Rust, Node.js, C++ Build Tools and `.env` |
| `run-server.cmd` | Starts the server (emails really sent) |
| `run-server-devmail.cmd` | Starts the server, emails go to `data\dev-mail\` |
| `show-dev-mail.cmd` | Opens the newest dev-mail email (one-time passwords, codes) |
| `run-desktop.cmd` | Builds and starts the desktop app (development mode) |
| `run-ui-in-browser.cmd` | Opens the app screens in your browser (extra test users) |
| `build-desktop-installer.cmd` | Builds the Windows installer (`.exe` / `.msi`) |
| `build-mobile-apk.cmd` | Builds the Android app into `dist\` (needs Flutter) |
| `run-mobile.cmd` | Runs the mobile app on a USB-connected phone (needs Flutter) |
| `reset-test-data.cmd` | Deletes the local test database and files (asks first) |

## If something goes wrong

| Problem | Fix |
|---|---|
| `could not read .env …` | Each setting must be one line of the form `NAME=value`. Spaces in values are fine; quotes are optional |
| `JWT_SECRET must be at least 32 characters` | Make it longer in `.env` |
| `linker 'link.exe' not found` | Install the C++ Build Tools (step 1) and reopen the window |
| `cannot listen on 0.0.0.0:8080` | Something else uses port 8080. Change `BIND_ADDR=0.0.0.0:8081` in `.env` and `SERVER_URL` in `desktop/ui/js/config.js` to `http://localhost:8081` |
| No email arrives | Check spam. Make sure `SMTP_*` lines in `.env` are right, or use `run-server-devmail.cmd` |
| Sign-in says "Cannot reach the server" | The server window isn't running, or the app was built with a different server address |
| Want to start over | Stop the server, run `reset-test-data.cmd`, start the server again |

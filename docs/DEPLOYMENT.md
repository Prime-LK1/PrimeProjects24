# Deployment

Everything runs from GitHub Actions when you push to the **`deploy`** branch:

| Workflow | Runs when the push changes… | What it does |
|---|---|---|
| **Deploy backend** (`deploy-backend.yml`) | server code, `deploy/` files | Runs the tests → builds the server Docker image → copies it to the Swarm manager over SSH → pushes it to your registry → `docker stack deploy`. If the new version doesn't start, Swarm rolls back to the previous one and the run fails. |
| **Build apps** (`build-apps.yml`) | `desktop/`, `mobile/` | Builds Windows `.exe` + `.msi`, macOS `.dmg`, Ubuntu `.deb` + `.AppImage`, Android `.apk` (universal + arm64) and publishes them as a GitHub Release. The **Downloads** table in the README always points to the newest one. |

Both can also be started by hand: **Actions → (workflow) → Run workflow**.

---

## 1. Install the workflows (once)

GitHub only runs workflows from `.github/workflows/`. They are kept in `deploy/github-workflows/`;
double-click **`install-github-workflows.cmd`** in the project folder, then commit and push:

```bat
git add .github deploy && git commit -m "CI/CD workflows" && git push
```

(Or copy the two `.yml` files into `.github\workflows\` yourself.)

## 2. Prepare the server (once)

Your existing Docker Swarm server is used as it is — PrimeProjects24 runs next to your other apps
as the stack `primeprojects24`:

- the image is built on GitHub, copied to the server over SSH, and pushed into **your own registry**;
- the server listens on **port 8024** (change with the `APP_PORT` secret) on the swarm manager,
  which also keeps the database and uploaded files (volume `primeprojects24_prime-data`);
- **your existing reverse proxy** provides HTTPS for the domain and forwards to that port.

**DNS:** point your domain (e.g. `projects.prime.lk`) at the server, like your other apps.

**Reverse proxy** — on Prime's server (Nginx, `pelaautomation.app`) run once, after the first deploy:

```sh
sudo bash ~/primeprojects24/setup-nginx-pp2.sh
```

It checks the backend, then adds only the `/pp2/` route to the existing HTTPS site (backup first,
`nginx -t`, automatic undo on any error) — other sites are not touched. The backend is then at
**`https://pelaautomation.app/pp2`** (API under `/pp2/api/…`). Other servers / domains:
`sudo DOMAIN=example.com APP_PORT=8024 bash setup-nginx-pp2.sh`, or configure it by hand — forward the
domain to `http://127.0.0.1:8024`, allow uploads up to 110 MB and WebSockets. Examples:

Nginx:
```nginx
server {
    server_name projects.prime.lk;
    client_max_body_size 110m;
    location / {
        proxy_pass http://127.0.0.1:8024;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 1h;
    }
    # listen 443 ssl; + your certificate lines (e.g. certbot --nginx -d projects.prime.lk)
}
```

Caddy:
```
projects.prime.lk {
    request_body { max_size 110MB }
    reverse_proxy 127.0.0.1:8024
}
```

Traefik (if it runs inside the swarm): ask me to switch the stack to Traefik labels instead of a port.

**Firewall:** port 8024 only needs to be reachable from the proxy — don't open it to the internet.

## 3. GitHub secrets

Repository → **Settings → Secrets and variables → Actions → New repository secret**.

### Backend deployment

| Secret | Required | Value |
|---|---|---|
| `DEPLOY_SSH_HOST` | ✅ | Server IP or hostname (a swarm **manager**) |
| `DEPLOY_SSH_PORT` | – | SSH port, if not `22` |
| `DEPLOY_SSH_USER` | ✅ | SSH user — `root`, or a user in the `docker` group |
| `DEPLOY_SSH_PASSWORD` | ✅ | That user's SSH password |
| `DEPLOY_SSH_KNOWN_HOSTS` | recommended | Output of `ssh-keyscan -p 22 <server>` — protects against a fake server. If missing, the workflow trusts whatever key the server shows. |
| `REGISTRY` | ✅ | Your registry as seen **from the server**, e.g. `localhost:5000` (no `https://`) |
| `REGISTRY_USER` | – | Only if your registry needs a login |
| `REGISTRY_PASSWORD` | – | Only if your registry needs a login |
| `APP_PORT` | – | Port the server listens on, default `8024` (pick a free one) |
| `SERVER_ENV` | ✅ | The complete production `.env` — see below |
| `FIREBASE_SERVICE_ACCOUNT_JSON` | – | Whole content of the Firebase **service-account** JSON (Firebase console → Project settings → Service accounts → Generate new private key). Without it phones get no push notifications. |

(Prefer an SSH key later? Put the private key in `DEPLOY_SSH_KEY` and delete `DEPLOY_SSH_PASSWORD`.)

**`SERVER_ENV`** — paste a full `.env` (same format as `.env.example`). For production:

```ini
PUBLIC_URL=https://pelaautomation.app/pp2
JWT_SECRET=<64+ random characters — NOT the one from your test .env>
SUPER_ADMIN_EMAIL=pela.eng.it@gmail.com
SUPER_ADMIN_NAME="Prime Admin"

SMTP_HOST=smtp.gmail.com
SMTP_PORT=587
SMTP_SECURITY=starttls
SMTP_USERNAME=pela.eng.it@gmail.com
SMTP_PASSWORD="xxxx xxxx xxxx xxxx"
MAIL_FROM="PrimeProjects24 <pela.eng.it@gmail.com>"

UTC_OFFSET=+05:30
SIGNUP_MODE=approval
ALLOWED_EMAIL_DOMAINS=
MEMBERS_CAN_CREATE_TASKS=false
REPORT_MIN_ROLE=manager
APP_RELEASE_TOKEN=<another long random text — same as the GitHub secret APP_RELEASE_TOKEN>
```

Leave out `DATA_DIR`, `BIND_ADDR`, `DATABASE_URL`, `DEV_MAIL` and `FCM_SERVICE_ACCOUNT_FILE` — the stack sets those.
A random `JWT_SECRET`: `openssl rand -base64 48` (or any password generator, 64 characters).

### App builds

| Secret | Required | Value |
|---|---|---|
| `APP_RELEASE_TOKEN` | recommended | Long random text, **the same value as `APP_RELEASE_TOKEN` in `SERVER_ENV`**. After each build the workflow reports the new version to the server, and installed apps show *"Update available"* with a link to the README Downloads. |
| `APP_SERVER_URL` | ✅ | Server address built into every app: `https://pelaautomation.app/pp2` (same as `PUBLIC_URL`). Users never type it. Changing it needs a new app build. |
| `ANDROID_KEYSTORE_BASE64` | ✅ * | Whole content of `secrets/prime-release.jks.base64.txt` |
| `ANDROID_KEYSTORE_PASSWORD` | ✅ * | From `secrets/README-android-signing.txt` |
| `ANDROID_KEY_ALIAS` | ✅ * | `primeprojects24` |
| `ANDROID_KEY_PASSWORD` | ✅ * | From `secrets/README-android-signing.txt` (same as the keystore password) |
| `GOOGLE_SERVICES_JSON` | ✅ * | Whole content of `mobile/android/app/google-services.json` |

\* The build still runs without them, but: without the keystore the APK is signed with a throw-away
key and **cannot update** an installed app; without `GOOGLE_SERVICES_JSON` it has no push notifications.

The desktop builds need no secrets. (Windows will show "Unknown publisher" in SmartScreen —
click *More info → Run anyway*. A code-signing certificate removes that; it can be added later.
Macs block the unsigned app on first open — users run `xattr -cr /Applications/PrimeProjects24.app` once;
an Apple Developer account ($99/year) for signing + notarization removes that.)

`GITHUB_TOKEN` is provided automatically — don't create it.

## 4. Deploy

```sh
git checkout -b deploy        # first time; later: git checkout deploy && git merge main
git push -u origin deploy
```

Watch it under **Actions**. A backend run takes about 10–15 minutes (Rust build + copying the image).
After the first deploy:

1. The Super Admin's one-time password is emailed to `SUPER_ADMIN_EMAIL`.
2. Open the desktop app (it already knows the server), sign in, set your password.

## Day-to-day

- **Update:** merge into `deploy` and push. Only the parts that changed are rebuilt.
- **Change settings** (`SERVER_ENV`, Firebase, port): edit the secret, then *Actions → Deploy backend → Run workflow*.
- **Logs:** `ssh deploy@server` → `docker service logs -f primeprojects24_server`
- **Status:** `docker stack services primeprojects24`
- **Roll back:** *Actions* → an earlier successful *Deploy backend* run → *Re-run all jobs*
  (or on the server: `docker service rollback primeprojects24_server`).
- **Backups:** the deploy copies `backup.sh` to `~/primeprojects24/`. On the server, `crontab -e` as `deploy`:
  `0 2 * * * $HOME/primeprojects24/backup.sh $HOME/backups >> $HOME/backup.log 2>&1`
  — and copy `~/backups` off the server regularly.
- **Data** lives in the Docker volume `primeprojects24_prime-data` on the node labelled
  `pp24.data=true` (the manager you deploy to, labelled automatically on the first deploy). The server runs as one
  replica on purpose (SQLite); don't scale it.

## Files

| File | Purpose |
|---|---|
| `deploy/Dockerfile` | Server image (Rust build → small Debian image) |
| `deploy/stack.yml` | Swarm stack: the server, on `APP_PORT` |
| `deploy/swarm-deploy.sh` | Runs on the manager: push to your registry, Firebase secret, node label, deploy, fail on rollback |
| `deploy/Caddyfile` | Only for the docker-compose setup |
| `deploy/backup.sh` | Nightly database + files backup |
| `deploy/setup-nginx-pp2.sh` | One-time: route `https://<domain>/pp2/` to the backend in the existing Nginx |
| `deploy/docker-compose.yml` | Alternative single-server setup without Swarm |
| `deploy/github-workflows/*.yml` | The workflows (install with `install-github-workflows.cmd`) |

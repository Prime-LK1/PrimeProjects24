# Deployment

Everything runs from GitHub Actions when you push to the **`deploy`** branch:

| Workflow | Runs when the push changes… | What it does |
|---|---|---|
| **Deploy backend** (`deploy-backend.yml`) | server code, `deploy/` files | Runs the tests → builds the server Docker image → pushes it to GitHub Container Registry (`ghcr.io/<owner>/primeprojects24-server`) → SSHes to the Swarm manager → `docker stack deploy`. If the new version doesn't start, Swarm rolls back to the previous one and the run fails. |
| **Build apps** (`build-apps.yml`) | `desktop/`, `mobile/` | Builds Windows `.exe` + `.msi`, Ubuntu `.deb` + `.AppImage`, Android `.apk` (universal + arm64) and publishes them as a GitHub Release. The **Downloads** table in the README always points to the newest one. |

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

Any Linux server with a public IP (Ubuntu 24.04 recommended, 2 GB RAM, disk for uploaded files).

```sh
# Docker
curl -fsSL https://get.docker.com | sh

# A user for deployments, allowed to run docker
sudo adduser --disabled-password --gecos "" deploy
sudo usermod -aG docker deploy

# Make this machine a one-node swarm (add more nodes later with `docker swarm join-token worker`)
sudo docker swarm init

# Firewall: SSH, HTTP, HTTPS (HTTP is needed for the Let's Encrypt certificate)
sudo ufw allow 22/tcp && sudo ufw allow 80/tcp && sudo ufw allow 443/tcp && sudo ufw allow 443/udp && sudo ufw enable
```

**DNS:** create an `A` record for your domain (e.g. `projects.prime.lk`) pointing to the server's IP
**before** the first deploy, so Caddy can get the HTTPS certificate.

**SSH key for GitHub** — on your own PC (Git Bash or PowerShell):

```sh
ssh-keygen -t ed25519 -N "" -C "github-deploy" -f pp24_deploy
# copy the PUBLIC key to the server:
#   on the server:  sudo -u deploy mkdir -p ~deploy/.ssh && sudo -u deploy nano ~deploy/.ssh/authorized_keys
#   paste the contents of pp24_deploy.pub, save, then:  sudo chmod 600 ~deploy/.ssh/authorized_keys
ssh-keyscan -p 22 <server-ip-or-name>      # output → secret DEPLOY_SSH_KNOWN_HOSTS
```

The **private** key file `pp24_deploy` goes into the secret `DEPLOY_SSH_KEY`; then delete it from your PC.

**Registry token** — the server must pull the private image from GitHub:
GitHub → your profile → *Settings → Developer settings → Personal access tokens → Tokens (classic)* →
*Generate new token (classic)*, scope **`read:packages`** only, no expiry (or set a reminder to renew).
Fine-grained tokens don't work with the container registry.

## 3. GitHub secrets

Repository → **Settings → Secrets and variables → Actions → New repository secret**.

### Backend deployment

| Secret | Required | Value |
|---|---|---|
| `DEPLOY_SSH_HOST` | ✅ | Server IP or hostname, e.g. `203.0.113.10` |
| `DEPLOY_SSH_PORT` | – | SSH port if not `22` |
| `DEPLOY_SSH_USER` | ✅ | `deploy` (must be in the `docker` group, on a **manager** node) |
| `DEPLOY_SSH_KEY` | ✅ | The whole **private** key file (`-----BEGIN OPENSSH PRIVATE KEY----- …`) |
| `DEPLOY_SSH_KNOWN_HOSTS` | ✅ | Output of `ssh-keyscan <server>` (protects against a fake server) |
| `GHCR_PULL_USER` | ✅ | The GitHub username that created the token below |
| `GHCR_PULL_TOKEN` | ✅ | Classic personal access token with `read:packages` |
| `DOMAIN` | ✅ | Domain only, e.g. `projects.prime.lk` (no `https://`) |
| `SERVER_ENV` | ✅ | The complete production `.env` — see below |
| `FIREBASE_SERVICE_ACCOUNT_JSON` | – | Whole content of the Firebase **service-account** JSON (Firebase console → Project settings → Service accounts → Generate new private key). Without it phones get no push notifications. |

**`SERVER_ENV`** — paste a full `.env` (same format as `.env.example`). For production:

```ini
PUBLIC_URL=https://projects.prime.lk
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
```

Leave out `DATA_DIR`, `BIND_ADDR`, `DATABASE_URL`, `DEV_MAIL` and `FCM_SERVICE_ACCOUNT_FILE` — the stack sets those.
A random `JWT_SECRET`: `openssl rand -base64 48` (or any password generator, 64 characters).

### App builds

| Secret | Required | Value |
|---|---|---|
| `ANDROID_KEYSTORE_BASE64` | ✅ * | Whole content of `secrets/prime-release.jks.base64.txt` |
| `ANDROID_KEYSTORE_PASSWORD` | ✅ * | From `secrets/README-android-signing.txt` |
| `ANDROID_KEY_ALIAS` | ✅ * | `primeprojects24` |
| `ANDROID_KEY_PASSWORD` | ✅ * | From `secrets/README-android-signing.txt` (same as the keystore password) |
| `GOOGLE_SERVICES_JSON` | ✅ * | Whole content of `mobile/android/app/google-services.json` |

\* The build still runs without them, but: without the keystore the APK is signed with a throw-away
key and **cannot update** an installed app; without `GOOGLE_SERVICES_JSON` it has no push notifications.

The desktop builds need no secrets. (Windows will show "Unknown publisher" in SmartScreen —
click *More info → Run anyway*. A code-signing certificate removes that; it can be added later.)

`GITHUB_TOKEN` is provided automatically — don't create it.

## 4. Deploy

```sh
git checkout -b deploy        # first time; later: git checkout deploy && git merge main
git push -u origin deploy
```

Watch it under **Actions**. The first backend run takes ~10 minutes (Rust build); later runs are cached.
After the first deploy:

1. The Super Admin's one-time password is emailed to `SUPER_ADMIN_EMAIL`.
2. Open the desktop app, enter `https://<DOMAIN>`, sign in, set your password.
3. Packages: GitHub → your profile/org → **Packages → primeprojects24-server** stays private.

## Day-to-day

- **Update:** merge into `deploy` and push. Only the parts that changed are rebuilt.
- **Change settings** (`SERVER_ENV`, Firebase, domain): edit the secret, then *Actions → Deploy backend → Run workflow*.
- **Logs:** `ssh deploy@server` → `docker service logs -f primeprojects24_server`
- **Status:** `docker stack services primeprojects24`
- **Roll back:** *Actions* → an earlier successful *Deploy backend* run → *Re-run all jobs*
  (or on the server: `docker service rollback primeprojects24_server`).
- **Backups:** the deploy copies `backup.sh` to `~/primeprojects24/`. On the server, `crontab -e` as `deploy`:
  `0 2 * * * $HOME/primeprojects24/backup.sh $HOME/backups >> $HOME/backup.log 2>&1`
  — and copy `~/backups` off the server regularly.
- **Data** lives in the Docker volume `primeprojects24_prime-data` on the node labelled
  `pp24.data=true` (the manager, set automatically on the first deploy). The server runs as one
  replica on purpose (SQLite); don't scale it.

## Files

| File | Purpose |
|---|---|
| `deploy/Dockerfile` | Server image (Rust build → small Debian image) |
| `deploy/stack.yml` | Swarm stack: server + Caddy (HTTPS) |
| `deploy/Caddyfile` | Reverse proxy, 110 MB upload limit, certificates for `{$DOMAIN}` |
| `deploy/swarm-deploy.sh` | Runs on the manager: secrets/configs by content hash, node label, deploy, fail on rollback |
| `deploy/backup.sh` | Nightly database + files backup |
| `deploy/docker-compose.yml` | Alternative single-server setup without Swarm |
| `deploy/github-workflows/*.yml` | The workflows (install with `install-github-workflows.cmd`) |

#!/usr/bin/env python3
"""Runs the mobile app end-to-end test (mobile/integration_test) against a real
server with demo data. The app runs as a phone-sized Linux window, so no phone
or emulator is needed.

    cargo build -p prime-server
    python3 tests/mobile_ui_test.py target/debug/prime-server [screenshot-dir]

Needs Flutter (with Linux desktop support), xvfb-run on headless machines, and
`pip install requests`.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import time

import requests

sys.path.insert(0, os.path.dirname(__file__))
import ui_smoke  # noqa: E402  (reuses its demo-data seeding)

ROOT = os.path.join(os.path.dirname(__file__), "..")


def main(server_bin, shots):
    data_dir = tempfile.mkdtemp(prefix="prime-mobile-")
    port = ui_smoke.PORT
    env = dict(os.environ, DATA_DIR=data_dir, BIND_ADDR=f"127.0.0.1:{port}", JWT_SECRET="ui-test-secret-ui-test-secret-1234567",
               SUPER_ADMIN_EMAIL="boss@prime.lk", SUPER_ADMIN_NAME="Prime Boss", SCHEDULER_INTERVAL_SECS="1", RUST_LOG="warn",
               SIGNUP_MODE="approval", ALLOWED_EMAIL_DOMAINS="prime.lk", APP_RELEASE_TOKEN="mobile-release-token")
    env.pop("SMTP_HOST", None)
    server = subprocess.Popen([server_bin], env=env)
    try:
        for _ in range(100):
            try:
                requests.get(ui_smoke.API + "/health", timeout=1)
                break
            except requests.ConnectionError:
                time.sleep(0.1)
        seed = ui_smoke.seed(data_dir)
        # a self-registration waiting for approval
        requests.post(ui_smoke.API + "/auth/register", json={"email": "ruwan.s@prime.lk", "full_name": "Ruwan Signup"}, timeout=10)
        code = ui_smoke.latest_code(data_dir, "ruwan.s@prime.lk")
        requests.post(ui_smoke.API + "/auth/register/verify", json={"email": "ruwan.s@prime.lk", "code": code, "password": "RuwanPass2026"}, timeout=10)

        shutil.rmtree(os.path.expanduser("~/.local/share/lk.pela.prime_mobile"), ignore_errors=True)  # fresh app data
        defines = [f"--dart-define=SERVER=http://127.0.0.1:{port}", f"--dart-define=SERVER_URL=http://127.0.0.1:{port}", f"--dart-define=SHOTS={os.path.abspath(shots)}",
                   f"--dart-define=KAS_TOKEN={seed['kas_token']}", f"--dart-define=DM_ID={seed['kasun_dm']}", "--dart-define=APP_BUILD=5", "--dart-define=APP_VERSION=1.0.5"]
        cmd = ["flutter", "test", "integration_test/app_test.dart", "-d", "linux", *defines]
        if not os.environ.get("DISPLAY") and shutil.which("xvfb-run"):
            cmd = ["xvfb-run", "-a", "-s", "-screen 0 1280x1024x24", *cmd]
        r = subprocess.run(cmd, cwd=os.path.join(ROOT, "mobile"))
        sys.exit(r.returncode)
    finally:
        server.terminate()


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/debug/prime-server", sys.argv[2] if len(sys.argv) > 2 else "/tmp/pp24-mobile-shots")

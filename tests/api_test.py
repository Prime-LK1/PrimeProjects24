#!/usr/bin/env python3
"""End-to-end API test for the PrimeProjects24 server.

Starts the server binary in a temporary data folder (dev-mail mode, no SMTP),
then walks through accounts, login, password resets and the task workflow.

    cargo build -p prime-server
    python3 tests/api_test.py target/debug/prime-server

Needs: pip install requests
"""

import glob
import os
import re
import subprocess
import sys
import tempfile
import time

import requests

PORT = 18080
BASE = f"http://127.0.0.1:{PORT}/api"
passed = 0


def check(cond, label):
    global passed
    if not cond:
        raise AssertionError(f"FAILED: {label}")
    passed += 1
    print(f"  ok  {label}")


def call(method, path, token=None, **kw):
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    return requests.request(method, BASE + path, headers=headers, timeout=10, **kw)


def latest_mail(data_dir, email, pattern):
    """Reads the newest dev-mail for `email` and extracts `pattern` group 1."""
    safe = re.sub(r"[^A-Za-z0-9]", "_", email)
    for _ in range(50):
        files = sorted(glob.glob(os.path.join(data_dir, "dev-mail", f"*-{safe}.txt")))
        if files:
            m = re.search(pattern, open(files[-1]).read())
            if m:
                return m.group(1)
        time.sleep(0.1)
    raise AssertionError(f"no mail for {email}")


def otp_of(data_dir, email):
    return latest_mail(data_dir, email, r"(?:One-time password|New one-time password):\s+(\S+)")


def first_login(data_dir, email, new_pw):
    otp = otp_of(data_dir, email)
    r = call("POST", "/auth/login", json={"email": email, "password": otp})
    check(r.status_code == 200 and r.json()["user"]["must_change_password"], f"{email} signs in with emailed OTP")
    tok = r.json()["access_token"]
    r = call("POST", "/auth/change-password", tok, json={"current_password": otp, "new_password": new_pw})
    check(r.status_code == 200 and not r.json()["user"]["must_change_password"], f"{email} sets own password")
    return r.json()["access_token"]


def main(server_bin):
    data_dir = tempfile.mkdtemp(prefix="prime-test-")
    env = dict(os.environ,
               DATA_DIR=data_dir,
               BIND_ADDR=f"127.0.0.1:{PORT}",
               JWT_SECRET="test-secret-test-secret-test-secret-123",
               SUPER_ADMIN_EMAIL="boss@prime.lk",
               SUPER_ADMIN_NAME="Prime Boss",
               SCHEDULER_INTERVAL_SECS="1",
               RUST_LOG="warn")
    env.pop("SMTP_HOST", None)
    server = subprocess.Popen([server_bin], env=env)
    try:
        for _ in range(100):
            try:
                if requests.get(BASE + "/health", timeout=1).ok:
                    break
            except requests.ConnectionError:
                time.sleep(0.1)
        run(data_dir)
    finally:
        server.terminate()
        server.wait()
    print(f"\nAll {passed} checks passed.")


def run(data_dir):
    print("Accounts & sign-in")
    boss_otp = otp_of(data_dir, "boss@prime.lk")
    r = call("POST", "/auth/login", json={"email": "boss@prime.lk", "password": "wrong"})
    check(r.status_code == 400, "wrong password rejected")
    r = call("POST", "/auth/login", json={"email": "boss@prime.lk", "password": boss_otp})
    pending = r.json()["access_token"]
    check(call("GET", "/users", pending).status_code == 403, "OTP session is blocked until password change")
    r = call("POST", "/auth/change-password", pending, json={"current_password": boss_otp, "new_password": "short"})
    check(r.status_code == 400, "weak password rejected")
    r = call("POST", "/auth/change-password", pending, json={"current_password": boss_otp, "new_password": "BossPass2026"})
    boss = r.json()["access_token"]
    check(call("GET", "/me", boss).json()["role"] == "super_admin", "super admin bootstrapped")

    def create(tok, email, name, role):
        return call("POST", "/users", tok, json={"email": email, "full_name": name, "role": role})

    r = create(boss, "anu@prime.lk", "Anu Admin", "admin")
    check(r.status_code == 200 and r.json()["email_sent"], "super admin creates admin, OTP emailed")
    admin = first_login(data_dir, "anu@prime.lk", "AdminPass2026")
    check(create(admin, "x@prime.lk", "X", "super_admin").status_code == 403, "admin cannot create super admin")
    check(create(admin, "anu@prime.lk", "Dup", "member").status_code == 409, "duplicate email rejected")
    mgr_id = create(admin, "mala@prime.lk", "Mala Manager", "manager").json()["user"]["id"]
    kas_id = create(admin, "kasun@prime.lk", "Kasun Member", "member").json()["user"]["id"]
    nim_id = create(admin, "nimal@prime.lk", "Nimal Member", "member").json()["user"]["id"]
    sam_id = create(admin, "sam@prime.lk", "Sam Viewer", "member").json()["user"]["id"]
    out_id = create(admin, "out@prime.lk", "Outsider", "member").json()["user"]["id"]
    mgr = first_login(data_dir, "mala@prime.lk", "MgrPass2026")
    kas = first_login(data_dir, "kasun@prime.lk", "KasPass2026")
    nim = first_login(data_dir, "nimal@prime.lk", "NimPass2026")
    sam = first_login(data_dir, "sam@prime.lk", "SamPass2026")
    out = first_login(data_dir, "out@prime.lk", "OutPass2026")
    check(len(call("GET", "/users", kas).json()) == 7, "every user sees the full user directory")

    print("Password resets")
    r = call("POST", f"/users/{kas_id}/reset-password", mgr)
    check(r.status_code == 200, "manager resets a member's password")
    check(call("GET", "/me", kas).json()["must_change_password"], "member must change password after reset")
    kas = first_login(data_dir, "kasun@prime.lk", "KasPass2027")
    check(call("POST", f"/users/{mgr_id}/reset-password", kas).status_code == 403, "member cannot reset others")
    call("POST", "/auth/forgot-password", json={"email": "nimal@prime.lk"})
    code = latest_mail(data_dir, "nimal@prime.lk", r"\n\s+(\d{6})\n")
    r = call("POST", "/auth/reset-password", json={"email": "nimal@prime.lk", "code": "000000", "new_password": "NimPass2027"})
    check(r.status_code == 400 or code == "000000", "wrong reset code rejected")
    r = call("POST", "/auth/reset-password", json={"email": "nimal@prime.lk", "code": code, "new_password": "NimPass2027"})
    check(r.status_code == 200, "forgot-password code resets password")
    r = call("POST", "/auth/login", json={"email": "nimal@prime.lk", "password": "NimPass2027"})
    nim = r.json()["access_token"]
    refresh = r.json()["refresh_token"]
    r = call("POST", "/auth/refresh", json={"refresh_token": refresh})
    check(r.status_code == 200, "refresh token gives new session")
    check(call("POST", "/auth/refresh", json={"refresh_token": refresh}).status_code == 401, "used refresh token cannot be reused")
    call("PATCH", f"/users/{out_id}", admin, json={"is_active": False})
    check(call("GET", "/me", out).status_code == 401, "deactivated user is signed out immediately")

    print("Tasks")
    now_ms = int(time.time() * 1000)
    day = 86_400_000
    task = {"title": "Prepare Q1 budget", "description": "Draft and circulate", "priority": "high",
            "deadline": now_ms + day, "assignee_ids": [kas_id, nim_id], "watcher_ids": [sam_id]}
    check(call("POST", "/tasks", kas, json=task).status_code == 403, "members cannot create tasks (default)")
    r = call("POST", "/tasks", mgr, json=task)
    check(r.status_code == 200, "manager creates task for two assignees with one viewer")
    t = r.json()
    tid = t["id"]
    check(t["status"] == "pending" and len(t["assignees"]) == 2 and len(t["watchers"]) == 1, "task detail correct")
    n = call("GET", "/notifications", kas).json()
    check(any(x["kind"] == "task_assigned" and x["data"]["task_id"] == tid for x in n), "assignee notified")
    check(any(x["kind"] == "task_visibility" for x in call("GET", "/notifications", sam).json()), "viewer notified")
    check(call("GET", f"/tasks/{tid}", out).status_code in (401, 404), "unrelated user cannot see task")
    check(len(call("GET", "/tasks?scope=watching", sam).json()) == 1, "viewer sees task in 'watching'")
    r = call("POST", f"/tasks/{tid}/status", sam, json={"status": "ongoing"})
    check(r.status_code == 403, "viewer cannot change status")
    r = call("POST", f"/tasks/{tid}/status", kas, json={"status": "overdue"})
    check(r.status_code == 400, "Overdue cannot be set by hand")
    r = call("POST", f"/tasks/{tid}/status", kas, json={"status": "ongoing"})
    check(r.status_code == 200 and r.json()["status"] == "ongoing", "assignee starts task")
    sam_notes = call("GET", "/notifications", sam).json()
    check(any(x["kind"] == "task_status" and "Ongoing" in x["title"] for x in sam_notes), "viewer notified of status change")
    r = call("POST", f"/tasks/{tid}/status", nim, json={"status": "completed"})
    check(r.status_code == 200 and r.json()["completed_by"]["id"] == nim_id, "on-time completion needs no reason")
    check(call("POST", f"/tasks/{tid}/status", kas, json={"status": "ongoing"}).status_code == 403, "assignee cannot reopen")
    check(call("POST", f"/tasks/{tid}/status", mgr, json={"status": "ongoing"}).status_code == 200, "creator reopens")
    check(call("PATCH", f"/tasks/{tid}", kas, json={"title": "x"}).status_code == 403, "assignee cannot edit task")

    print("Overdue workflow")
    r = call("POST", "/tasks", mgr, json={**task, "title": "Quick task", "deadline": int(time.time() * 1000) + 1500})
    qid = r.json()["id"]
    time.sleep(3.5)
    t = call("GET", f"/tasks/{qid}", kas).json()
    check(t["status"] == "overdue" and t["history"][-1]["changed_by"] is None, "scheduler marks task Overdue")
    check(any("Overdue" in x["title"] for x in call("GET", "/notifications", sam).json()), "viewer notified of Overdue")
    r = call("POST", f"/tasks/{qid}/status", kas, json={"status": "ongoing"})
    check(r.status_code == 400, "overdue task cannot go back to Ongoing")
    r = call("POST", f"/tasks/{qid}/status", kas, json={"status": "completed"})
    check(r.status_code == 400 and "reason" in r.json()["message"], "completing Overdue without reason rejected")
    r = call("POST", f"/tasks/{qid}/status", kas, json={"status": "completed", "reason": "ok"})
    check(r.status_code == 400, "too-short reason rejected")
    r = call("POST", f"/tasks/{qid}/status", kas, json={"status": "completed", "reason": "Supplier delivered late"})
    check(r.status_code == 200 and r.json()["overdue_reason"] == "Supplier delivered late", "completed with overdue reason")

    r = call("POST", "/tasks", mgr, json={**task, "title": "Extend me", "deadline": int(time.time() * 1000) + 1500})
    eid = r.json()["id"]
    call("POST", f"/tasks/{eid}/status", kas, json={"status": "ongoing"})
    time.sleep(3.5)
    check(call("GET", f"/tasks/{eid}", mgr).json()["status"] == "overdue", "second task overdue")
    r = call("PATCH", f"/tasks/{eid}", mgr, json={"deadline": int(time.time() * 1000) + day})
    check(r.json()["status"] == "ongoing", "extending deadline returns Overdue task to Ongoing")

    print("Assignees, viewers & lists")
    r = call("PUT", f"/tasks/{tid}/watchers", mgr, json={"user_ids": [sam_id, kas_id]})
    check([w["id"] for w in r.json()["watchers"]] == [sam_id], "assignee not duplicated as viewer")
    r = call("PUT", f"/tasks/{tid}/assignees", mgr, json={"user_ids": [kas_id, sam_id]})
    j = r.json()
    check(len(j["assignees"]) == 2 and j["watchers"] == [], "viewer promoted to assignee")
    check(call("PUT", f"/tasks/{tid}/assignees", mgr, json={"user_ids": []}).status_code == 400, "task needs an assignee")
    check(call("GET", f"/tasks/{tid}", nim).status_code == 404, "removed assignee loses access")
    check(len(call("GET", "/tasks?scope=all", admin).json()) == 3, "admin lists all tasks")
    check(call("GET", "/tasks?scope=all", kas).status_code == 403, "member cannot list all tasks")
    check(len(call("GET", "/tasks?status=completed", kas).json()) == 1, "filter by status")
    unread = call("GET", "/notifications/unread-count", kas).json()["unread"]
    call("POST", "/notifications/read-all", kas)
    check(unread > 0 and call("GET", "/notifications/unread-count", kas).json()["unread"] == 0, "mark notifications read")
    check(call("DELETE", f"/tasks/{tid}", mgr).status_code == 200, "creator deletes task")
    check(call("GET", f"/tasks/{tid}", mgr).status_code == 404, "deleted task gone")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/debug/prime-server")

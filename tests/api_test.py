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

import json
import threading

import requests
import websocket  # pip install websocket-client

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
               SIGNUP_MODE="approval",
               FILE_JOB_EVERY_TICKS="1",
               ALLOWED_EMAIL_DOMAINS="prime.lk",
               APP_RELEASE_TOKEN="release-token-123",
               RUST_LOG="warn")
    env.pop("SMTP_HOST", None)
    fcm = start_fake_fcm(data_dir)
    env.update(FCM_SERVICE_ACCOUNT_FILE=fcm["account_file"], FCM_API_BASE=fcm["base"])
    server = subprocess.Popen([server_bin], env=env)
    try:
        for _ in range(100):
            try:
                if requests.get(BASE + "/health", timeout=1).ok:
                    break
            except requests.ConnectionError:
                time.sleep(0.1)
        ctx = run(data_dir)
        run_chat(ctx)
        run_signup_permissions_receipts(ctx, data_dir)
        run_push_and_qr(ctx, fcm)
        run_reports_limits_expiry(ctx, data_dir)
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
    desc = f"Ask @[Sam Viewer]({sam_id}) to review; FYI @[Mala Manager]({mgr_id})"
    check(call("PATCH", f"/tasks/{tid}", mgr, json={"description": desc}).json()["description"] == desc, "mentions saved in the description")
    n = [x for x in call("GET", "/notifications", sam).json() if x["kind"] == "mention"]
    check(len(n) == 1 and "mentioned you in the task" in n[0]["title"] and "@Sam Viewer" in n[0]["body"]
          and n[0]["data"]["task_id"] == tid, "a viewer mentioned in the description is notified (plain @name)")
    call("PATCH", f"/tasks/{tid}", mgr, json={"description": desc + " — updated"})
    check(len([x for x in call("GET", "/notifications", sam).json() if x["kind"] == "mention"]) == 1, "editing doesn't notify the same person twice")
    check(call("DELETE", f"/tasks/{tid}", mgr).status_code == 200, "creator deletes task")
    check(call("GET", f"/tasks/{tid}", mgr).status_code == 404, "deleted task gone")
    return dict(admin=admin, mgr=mgr, kas=kas, nim=nim, sam=sam, mgr_id=mgr_id, kas_id=kas_id, nim_id=nim_id, sam_id=sam_id)


class Live:
    """Collects real-time events from the WebSocket for one user."""

    def __init__(self, token):
        self.events = []
        self.ws = websocket.create_connection(f"ws://127.0.0.1:{PORT}/api/ws?token={token}", timeout=10)
        self.hello = json.loads(self.ws.recv())
        threading.Thread(target=self._loop, daemon=True).start()

    def _loop(self):
        try:
            while True:
                msg = self.ws.recv()
                if msg:
                    self.events.append(json.loads(msg))
        except Exception:
            pass

    def send(self, obj):
        self.ws.send(json.dumps(obj))

    def wait_for(self, pred, timeout=5):
        end = time.time() + timeout
        while time.time() < end:
            for e in list(self.events):
                if pred(e):
                    return e
            time.sleep(0.05)
        return None


def make_png(w, h, rgb=(138, 42, 43)):
    """A plain-colour PNG without any imaging library."""
    import struct, zlib
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + \
        chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def upload(token, name, data):
    return requests.post(BASE + "/files", headers={"Authorization": f"Bearer {token}"},
                         files={"file": (name, data)}, timeout=120)


def run_chat(c):
    admin, mgr, kas, nim, sam = c["admin"], c["mgr"], c["kas"], c["nim"], c["sam"]
    mgr_id, kas_id, nim_id, sam_id = c["mgr_id"], c["kas_id"], c["nim_id"], c["sam_id"]

    print("Real-time connection")
    live_kas, live_sam, live_mgr = Live(kas), Live(sam), Live(mgr)
    check(live_kas.hello == {"type": "hello", "user_id": kas_id}, "WebSocket connects with token")
    try:
        websocket.create_connection(f"ws://127.0.0.1:{PORT}/api/ws?token=bad", timeout=5)
        check(False, "bad token rejected")
    except websocket.WebSocketBadStatusException:
        check(True, "WebSocket rejects bad token")

    print("Online status")
    users = {u["id"]: u for u in call("GET", "/users", kas).json()}
    check(users[sam_id]["online"] and not users[nim_id]["online"], "user list shows who is online")
    live_nim = Live(nim)
    check(live_kas.wait_for(lambda e: e["type"] == "presence" and e["user_id"] == nim_id and e["online"]) is not None,
          "others are told live when someone comes online")
    live_nim.ws.close()
    e = live_kas.wait_for(lambda e: e["type"] == "presence" and e["user_id"] == nim_id and not e["online"])
    check(e is not None and e["last_seen_at"] > 0, "…and when they go offline, with the last-seen time")
    u = next(u for u in call("GET", "/users", kas).json() if u["id"] == nim_id)
    check(not u["online"] and u["last_seen_at"] == e["last_seen_at"], "last seen is kept for later")

    print("Main chat")
    convs = call("GET", "/conversations", kas).json()
    main = next(x for x in convs if x["kind"] == "main")
    check(main["member_count"] == 7, "everyone is in the main chat")
    r = call("POST", f"/conversations/{main['id']}/messages", kas, json={"body": "Hello team"})
    hello = r
    check(r.status_code == 200 and r.json()["sender"]["id"] == kas_id, "post in main chat")
    check(live_sam.wait_for(lambda e: e["type"] == "message_new" and e["message"]["body"] == "Hello team") is not None,
          "other users receive the message live")
    nim_main = next(x for x in call("GET", "/conversations", nim).json() if x["kind"] == "main")
    check(nim_main["unread_count"] == 1 and nim_main["last_message"]["body"] == "Hello team", "unread count and preview")
    call("POST", f"/conversations/{main['id']}/read", nim)
    nim_main = next(x for x in call("GET", "/conversations", nim).json() if x["kind"] == "main")
    check(nim_main["unread_count"] == 0, "mark conversation read")
    check(call("POST", f"/conversations/{main['id']}/messages", kas, json={"body": "   "}).status_code == 400, "empty message rejected")

    print("Reactions")
    hello_id = hello.json()["id"]
    FACEPALM = "\U0001F926\u200d\u2642\ufe0f"
    r = call("PUT", f"/messages/{hello_id}/reaction", sam, json={"emoji": "👍"})
    check(r.status_code == 200 and [(x["emoji"], x["user"]["id"]) for x in r.json()["reactions"]] == [("👍", sam_id)], "react with 👍")
    check(live_kas.wait_for(lambda e: e["type"] == "message_updated" and e["message"]["id"] == hello_id
                            and len(e["message"]["reactions"]) == 1) is not None, "reaction appears live for others")
    call("PUT", f"/messages/{hello_id}/reaction", nim, json={"emoji": FACEPALM})
    r = call("PUT", f"/messages/{hello_id}/reaction", sam, json={"emoji": "😂"})
    check(sorted((x["emoji"], x["user"]["full_name"]) for x in r.json()["reactions"]) == sorted([("😂", "Sam Viewer"), (FACEPALM, "Nimal Member")]),
          "one reaction per person: a new emoji replaces mine; names show who reacted")
    r = call("DELETE", f"/messages/{hello_id}/reaction", sam)
    check([x["user"]["id"] for x in r.json()["reactions"]] == [nim_id], "removing takes away only my reaction")
    check(call("PUT", f"/messages/{hello_id}/reaction", sam, json={"emoji": "❤️"}).status_code == 400, "only the four reactions are allowed")
    check(any(len(m["reactions"]) == 1 for m in call("GET", f"/conversations/{main['id']}/messages", kas).json() if m["id"] == hello_id),
          "reactions load with the messages")

    print("Replies & mentions")
    body = f"Agreed @[Nimal Member]({nim_id}), see above"
    r = call("POST", f"/conversations/{main['id']}/messages", sam, json={"body": body, "reply_to_id": hello_id})
    check(r.status_code == 200 and r.json()["reply_to"]["id"] == hello_id and r.json()["reply_to"]["body"] == "Hello team"
          and r.json()["reply_to"]["sender"]["id"] == kas_id, "reply carries a preview of the quoted message")
    check(live_kas.wait_for(lambda e: e["type"] == "message_new" and (e["message"].get("reply_to") or {}).get("id") == hello_id) is not None,
          "replies arrive live with the quote")
    n = [x for x in call("GET", "/notifications", nim).json() if x["kind"] == "mention"]
    check(len(n) == 1 and "Sam Viewer mentioned you" in n[0]["title"] and "@Nimal Member" in n[0]["body"] and "](" not in n[0]["body"],
          "the mentioned person is notified, text shown as plain @name")
    check(not [x for x in call("GET", "/notifications", kas).json() if x["kind"] == "mention"], "people not mentioned aren't notified")
    dm = call("POST", "/conversations/direct", mgr, json={"user_id": kas_id}).json()
    r = call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "x", "reply_to_id": hello_id})
    check(r.status_code == 400, "can't reply to a message from another chat")

    print("Forwarding")
    mention_msg = call("GET", f"/conversations/{main['id']}/messages", sam).json()[-1]   # "Agreed @[Nimal Member](…)"
    nim_mentions = len([x for x in call("GET", "/notifications", nim).json() if x["kind"] == "mention"])
    dm_sn = call("POST", "/conversations/direct", sam, json={"user_id": nim_id}).json()
    r = call("POST", f"/messages/{mention_msg['id']}/forward", sam, json={"conversation_ids": [dm_sn["id"]]})
    check(r.status_code == 200 and r.json()["forwarded"] == 1, "forward a message to a chat")
    fwd = call("GET", f"/conversations/{dm_sn['id']}/messages", nim).json()[-1]
    check(fwd["forwarded"] and fwd["sender"]["id"] == sam_id and fwd["body"] == "Agreed @Nimal Member, see above"
          and fwd["reply_to"] is None, "the copy is labelled Forwarded, sent by me, mentions as plain text")
    check(len([x for x in call("GET", "/notifications", nim).json() if x["kind"] == "mention"]) == nim_mentions,
          "forwarding doesn't notify mentioned people again")
    # a file: forward to two chats at once; the copies survive deleting the original
    att = upload(kas, "plan.pdf", b"%PDF-1.4 forward me").json()
    orig = call("POST", f"/conversations/{main['id']}/messages", kas, json={"body": "", "attachment_ids": [att["id"]]}).json()
    dm_kn = call("POST", "/conversations/direct", kas, json={"user_id": nim_id}).json()
    dm_ks = call("POST", "/conversations/direct", kas, json={"user_id": sam_id}).json()
    r = call("POST", f"/messages/{orig['id']}/forward", kas, json={"conversation_ids": [dm_kn["id"], dm_ks["id"]]})
    check(r.status_code == 200 and r.json()["forwarded"] == 2, "forward a file to two chats at once")
    copy = call("GET", f"/conversations/{dm_kn['id']}/messages", nim).json()[-1]
    check(copy["forwarded"] and len(copy["attachments"]) == 1 and copy["attachments"][0]["id"] != att["id"]
          and copy["attachments"][0]["file_name"] == "plan.pdf", "files are copied as new attachments")
    call("DELETE", f"/messages/{orig['id']}", kas)
    r = call("GET", f"/files/{copy['attachments'][0]['id']}", nim)
    check(r.status_code == 200 and r.content == b"%PDF-1.4 forward me", "the forwarded file still works after the original is deleted")
    # destinations I can't write to → nothing is sent anywhere
    before = len(call("GET", f"/conversations/{dm_kn['id']}/messages", kas).json())
    r = call("POST", f"/messages/{hello_id}/forward", kas, json={"conversation_ids": [dm_kn["id"], dm_sn["id"]]})
    check(r.status_code in (403, 404) and len(call("GET", f"/conversations/{dm_kn['id']}/messages", kas).json()) == before,
          "a chat I'm not in is refused, and nothing is sent")
    check(call("POST", f"/messages/{hello_id}/forward", kas, json={"conversation_ids": []}).status_code == 400, "at least one chat")

    print("Direct chats")
    r = call("POST", "/conversations/direct", mgr, json={"user_id": kas_id})
    dm = r.json()
    check(r.status_code == 200 and dm["name"] == "Kasun Member" and dm["kind"] == "direct", "manager opens direct chat")
    check(call("POST", "/conversations/direct", kas, json={"user_id": mgr_id}).json()["id"] == dm["id"], "same chat from both sides")
    check(call("POST", "/conversations/direct", kas, json={"user_id": kas_id}).status_code == 400, "no chat with yourself")
    check(call("GET", f"/conversations/{dm['id']}/messages", admin).status_code == 404, "admins cannot read others' direct chats")
    call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "Can you check the budget?"})
    e = live_kas.wait_for(lambda e: e["type"] == "message_new" and e["message"]["conversation_id"] == dm["id"])
    check(e is not None and e["muted"] is False, "recipient gets live message (for desktop notification)")
    live_kas.send({"type": "typing", "conversation_id": dm["id"]})
    check(live_mgr.wait_for(lambda e: e["type"] == "typing" and e["user"]["id"] == kas_id) is not None, "typing indicator")
    call("POST", f"/conversations/{dm['id']}/mute", kas, json={"muted": True})
    call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "ping"})
    check(live_kas.wait_for(lambda e: e["type"] == "message_new" and e["message"]["body"] == "ping" and e["muted"]) is not None,
          "muted chat flagged on live messages")

    print("Messages: edit & delete")
    m = call("POST", f"/conversations/{dm['id']}/messages", kas, json={"body": "Will do tmrw"}).json()
    check(call("PATCH", f"/messages/{m['id']}", mgr, json={"body": "hack"}).status_code == 403, "cannot edit others' messages")
    r = call("PATCH", f"/messages/{m['id']}", kas, json={"body": "Will do tomorrow"})
    check(r.json()["body"] == "Will do tomorrow" and r.json()["edited_at"], "edit own message")
    check(live_mgr.wait_for(lambda e: e["type"] == "message_updated" and e["message"]["id"] == m["id"]) is not None, "edit pushed live")
    msgs = call("GET", f"/conversations/{dm['id']}/messages?limit=2", mgr).json()
    check(len(msgs) == 2 and msgs[-1]["id"] == m["id"], "message history paging (oldest first)")
    older = call("GET", f"/conversations/{dm['id']}/messages?before={msgs[0]['created_at']}", mgr).json()
    check(len(older) >= 1, "load older messages")

    print("Group chats")
    r = call("POST", "/conversations/group", kas, json={"name": "Budget team", "member_ids": [nim_id]})
    g = r.json()
    check(r.status_code == 200 and g["member_count"] == 2 and g["can_manage"], "member creates a group chat")
    check(call("GET", f"/conversations/{g['id']}/messages", sam).status_code == 404, "non-members cannot read the group")
    check(call("POST", f"/conversations/{g['id']}/members", nim, json={"user_ids": [sam_id]}).status_code == 403,
          "only group admins add members")
    call("POST", f"/conversations/{g['id']}/members", kas, json={"user_ids": [sam_id]})
    check(live_sam.wait_for(lambda e: e["type"] == "conversation_updated" and e["conversation_id"] == g["id"]) is not None,
          "added member is told live")
    msgs = call("GET", f"/conversations/{g['id']}/messages", sam).json()
    check(any(x["kind"] == "system" and "added Sam Viewer" in x["body"] for x in msgs), "system message for added member")
    r = call("PATCH", f"/conversations/{g['id']}", kas, json={"name": "Budget 2027"})
    check(r.json()["name"] == "Budget 2027", "rename group")
    call("DELETE", f"/conversations/{g['id']}/members/{sam_id}", kas)
    check(live_sam.wait_for(lambda e: e["type"] == "conversation_removed") is not None, "removed member told live")
    call("DELETE", f"/conversations/{g['id']}/members/{kas_id}", kas)
    d = call("GET", f"/conversations/{g['id']}", nim).json()
    check(d["members"][0]["user"]["id"] == nim_id and d["members"][0]["is_admin"], "last admin leaves → next member becomes admin")

    print("Files")
    r = upload(kas, "C:\\docs\\notes ü.txt", b"budget figures")
    f = r.json()
    check(r.status_code == 200 and f["file_name"] == "notes ü.txt" and f["mime_type"] == "text/plain" and f["expires_at"] is None,
          "upload small file")
    r = call("POST", f"/conversations/{dm['id']}/messages", kas, json={"body": "", "attachment_ids": [f["id"]]})
    fm = r.json()
    check(r.status_code == 200 and fm["kind"] == "file" and fm["attachments"][0]["id"] == f["id"], "send file in chat")
    r = call("GET", f"/files/{f['id']}", mgr)
    check(r.content == b"budget figures" and "filename*=UTF-8''notes%20%C3%BC.txt" in r.headers["content-disposition"],
          "recipient downloads file")
    check(requests.get(f"{BASE}/files/{f['id']}?token={mgr}", timeout=10).status_code == 200, "download with ?token=")
    check(call("GET", f"/files/{f['id']}", sam).status_code == 404, "outsider cannot download")
    check(call("POST", f"/conversations/{main['id']}/messages", kas, json={"attachment_ids": [f["id"]]}).status_code == 400,
          "file cannot be reused in another message")
    big = upload(kas, "video.mp4", b"\0" * (21 * 1024 * 1024)).json()
    days = (big["expires_at"] - big["created_at"]) / 86_400_000
    check(big["mime_type"] == "video/mp4" and days == 30, "file over 20 MB gets 30-day expiry")
    r = upload(kas, "huge.bin", b"\0" * (100 * 1024 * 1024 + 1))
    check(r.status_code == 413, "file over 100 MB rejected")
    call("DELETE", f"/messages/{fm['id']}", kas)
    check(call("GET", f"/files/{f['id']}", kas).status_code == 410, "deleting a message deletes its file")

    print("Task chat & task files")
    t = call("POST", "/tasks", mgr, json={"title": "Site visit report", "deadline": int(time.time() * 1000) + 86_400_000,
                                         "assignee_ids": [kas_id], "watcher_ids": [sam_id]}).json()
    conv = t["conversation_id"]
    check(live_sam.wait_for(lambda e: e["type"] == "notification_new" and e["notification"]["data"].get("task_id") == t["id"]) is not None,
          "viewer gets live notification (desktop popup)")
    msgs = call("GET", f"/conversations/{conv}/messages", sam).json()
    check(msgs[0]["kind"] == "system" and "created this task" in msgs[0]["body"], "task chat starts with system message")
    r = call("POST", f"/conversations/{conv}/messages", sam, json={"body": "I can join the visit"})
    check(r.status_code == 200, "viewer chats in task chat")
    check(call("GET", f"/conversations/{conv}/messages", nim).status_code == 404, "unrelated user cannot read task chat")
    check(call("GET", f"/conversations/{conv}/messages", admin).status_code == 200, "admin can read any task chat")
    call("POST", f"/tasks/{t['id']}/status", kas, json={"status": "ongoing"})
    check(live_sam.wait_for(lambda e: e["type"] == "message_new" and e["message"]["conversation_id"] == conv
                            and "Pending → Ongoing" in e["message"]["body"]) is not None, "status change appears live in task chat")
    check(live_sam.wait_for(lambda e: e["type"] == "task_updated" and e["task_id"] == t["id"]) is not None, "task_updated event")
    f1 = upload(kas, "photo.jpg", b"\xff\xd8jpegdata").json()
    f2 = upload(kas, "plan.pdf", b"%PDF-1.4").json()
    r = call("POST", f"/tasks/{t['id']}/attachments", kas, json={"attachment_ids": [f1["id"], f2["id"]]})
    check(r.status_code == 200 and len(r.json()["attachments"]) == 2, "assignee attaches several files to task")
    check(call("GET", f"/files/{f2['id']}", sam).status_code == 200, "viewer downloads task file")
    f3 = upload(sam, "x.txt", b"x").json()
    check(call("POST", f"/tasks/{t['id']}/attachments", sam, json={"attachment_ids": [f3["id"]]}).status_code == 403,
          "viewer cannot attach files to the task itself")
    r = call("DELETE", f"/tasks/{t['id']}/attachments/{f1['id']}", mgr)
    check([a["expired"] for a in r.json()["attachments"]] == [True, False], "creator removes a task file")

    print("Checklist & files at task creation")
    c1, c2 = upload(mgr, "scope.pdf", b"%PDF-1.4 scope").json(), upload(mgr, "site.jpg", b"\xff\xd8site").json()
    base = {"title": "Prepare handover", "deadline": int(time.time() * 1000) + 86_400_000, "assignee_ids": [kas_id], "watcher_ids": [sam_id]}
    r = call("POST", "/tasks", mgr, json={**base, "checklist": ["Collect drawings", "  ", " Test alarms "], "attachment_ids": [c1["id"], c2["id"]]})
    ct = r.json()
    check(r.status_code == 200 and [(i["text"], i["done"]) for i in ct["checklist"]] == [("Collect drawings", False), ("Test alarms", False)],
          "task created with a checklist (blank lines skipped, order kept)")
    check([a["file_name"] for a in ct["attachments"]] == ["scope.pdf", "site.jpg"], "task created with files")
    m = [x for x in call("GET", f"/conversations/{ct['conversation_id']}/messages", kas).json() if x["kind"] == "file"]
    check(len(m) == 1 and len(m[0]["attachments"]) == 2, "files chosen at creation also appear in the task chat")
    check(call("GET", f"/files/{c1['id']}", sam).status_code == 200, "viewer can download a file added at creation")
    n_before = len(call("GET", "/tasks?scope=created", mgr).json())
    r = call("POST", "/tasks", mgr, json={**base, "attachment_ids": [c1["id"]]})
    check(r.status_code == 400 and len(call("GET", "/tasks?scope=created", mgr).json()) == n_before, "a bad file id creates no task at all")
    i1, i2 = [i["id"] for i in ct["checklist"]]
    tick = lambda tok, item, done: call("POST", f"/tasks/{ct['id']}/checklist/{item}", tok, json={"done": done})
    r = tick(kas, i1, True)
    it = r.json()["checklist"][0]
    check(r.status_code == 200 and it["done"] and it["done_by"]["id"] == kas_id and it["done_at"], "assignee ticks an item")
    check(live_sam.wait_for(lambda e: e["type"] == "task_updated" and e["task_id"] == ct["id"]) is not None, "ticks are live")
    check(tick(sam, i2, True).json()["checklist_done"] == 2, "viewer ticks an item")
    r = tick(sam, i1, False)
    check(r.status_code == 200 and not r.json()["checklist"][0]["done"] and r.json()["checklist"][0]["done_by"] is None, "viewer unticks an assignee's item")
    check(tick(nim, i1, True).status_code == 404, "someone not on the task can't tick")
    check(tick(kas, "nope", True).status_code == 404, "unknown item → 404")
    s = next(x for x in call("GET", "/tasks", kas).json() if x["id"] == ct["id"])
    check((s["checklist_done"], s["checklist_total"]) == (1, 2), "task list shows checklist progress")
    new = [{"id": i2, "text": "Test all alarms"}, {"text": "Hand over keys"}]
    check(call("PATCH", f"/tasks/{ct['id']}", kas, json={"checklist": new}).status_code == 403, "assignee can't edit the checklist lines")
    r = call("PATCH", f"/tasks/{ct['id']}", mgr, json={"checklist": new}).json()
    check([(i["text"], i["done"]) for i in r["checklist"]] == [("Test all alarms", True), ("Hand over keys", False)],
          "creator edits the checklist: rename keeps the tick, add, remove, reorder")
    check(len(call("PATCH", f"/tasks/{ct['id']}", mgr, json={"title": "Prepare the handover"}).json()["checklist"]) == 2, "other edits leave the checklist alone")
    check(call("POST", "/tasks", mgr, json={**base, "checklist": ["x"] * 101}).status_code == 400, "at most 100 items")

    print("Devices & deactivation")
    check(call("POST", "/devices", kas, json={"platform": "android", "token": "fcm-token-1"}).status_code == 200, "register phone")
    check(call("POST", "/devices", kas, json={"platform": "windows", "token": "x"}).status_code == 400, "bad platform rejected")
    call("PATCH", f"/users/{sam_id}", admin, json={"is_active": False})
    time.sleep(0.5)
    try:
        live_sam.ws.send(json.dumps({"type": "ping"}))
        time.sleep(0.3)
        live_sam.ws.send(json.dumps({"type": "ping"}))
        closed = not live_sam.ws.connected or live_sam.wait_for(lambda e: e["type"] == "pong", 1) is None
    except Exception:
        closed = True
    check(closed, "deactivated user's live connection is closed")


def run_signup_permissions_receipts(c, data_dir):
    admin, mgr, kas, nim = c["admin"], c["mgr"], c["kas"], c["nim"]
    kas_id, nim_id = c["kas_id"], c["nim_id"]

    print("Self-registration")
    pc = call("GET", "/public-config").json()
    check(pc == {"signup_mode": "approval", "allowed_email_domains": ["prime.lk"]}, "public config (no sign-in)")
    r = call("POST", "/auth/register", json={"email": "someone@gmail.com", "full_name": "Out Sider"})
    check(r.status_code == 400 and "@prime.lk" in r.json()["message"], "only company email domains can sign up")
    r = call("POST", "/auth/register", json={"email": "Neela@Prime.lk", "full_name": "Neela New"})
    check(r.status_code == 200, "sign-up step 1 emails a code")
    code = latest_mail(data_dir, "neela@prime.lk", r"sign-up code is:\s+(\d{6})")
    bad = "000000" if code != "000000" else "111111"
    r = call("POST", "/auth/register/verify", json={"email": "neela@prime.lk", "code": bad, "password": "NeelaPass2026"})
    check(r.status_code == 400, "wrong sign-up code rejected")
    r = call("POST", "/auth/register/verify", json={"email": "neela@prime.lk", "code": code, "password": "weak"})
    check(r.status_code == 400 and "8 characters" in r.json()["message"], "weak password rejected at sign-up")
    r = call("POST", "/auth/register/verify", json={"email": "neela@prime.lk", "code": code, "password": "NeelaPass2026"})
    check(r.status_code == 200 and r.json()["status"] == "pending_approval" and r.json()["tokens"] is None, "sign-up waits for approval")
    r = call("POST", "/auth/login", json={"email": "neela@prime.lk", "password": "NeelaPass2026"})
    check(r.status_code == 403 and "waiting" in r.json()["message"], "pending account cannot sign in yet")
    notes = call("GET", "/notifications", admin).json()
    check(any(n["kind"] == "user_signup" and "Neela New" in n["title"] for n in notes), "administrators notified of the sign-up")
    neela = next(u for u in call("GET", "/users", admin).json() if u["email"] == "neela@prime.lk")
    check(neela["pending_approval"] and neela["registered_via"] == "self", "admins see the pending sign-up")
    check(all(u["email"] != "neela@prime.lk" for u in call("GET", "/users", kas).json()), "members don't see pending sign-ups")
    check(call("POST", f"/users/{neela['id']}/approve", mgr).status_code == 403, "only administrators approve")
    live_kas = Live(kas)
    r = call("POST", f"/users/{neela['id']}/approve", admin)
    check(r.status_code == 200 and not r.json()["pending_approval"] and r.json()["is_active"], "administrator approves")
    check(live_kas.wait_for(lambda e: e["type"] == "users_changed") is not None,
          "other users are told live to reload the user list")
    check(any(u["email"] == "neela@prime.lk" for u in call("GET", "/users", kas).json()), "approved user appears for members")

    print("Profile pictures")
    r = requests.put(BASE + "/me/avatar", headers={"Authorization": f"Bearer {kas}"},
                     files={"file": ("me.png", make_png(400, 300))}, timeout=20)
    check(r.status_code == 200 and r.json()["avatar_version"], "upload my profile picture")
    ver = r.json()["avatar_version"]
    check(live_kas.wait_for(lambda e: e["type"] == "users_changed") is not None, "everyone is told to refresh pictures")
    me_in_list = next(u for u in call("GET", "/users", nim).json() if u["id"] == kas_id)
    check(me_in_list["avatar_version"] == ver, "the user list carries the picture version")
    r = call("GET", f"/users/{kas_id}/avatar?v={ver}", nim)
    check(r.status_code == 200 and r.headers["content-type"] == "image/jpeg" and r.content[:2] == b"\xff\xd8"
          and "immutable" in r.headers.get("cache-control", ""), "others get it as a cacheable JPEG")
    import struct
    sof = r.content.find(b"\xff\xc0")
    check(struct.unpack(">HH", r.content[sof + 5:sof + 9]) == (256, 256), "cropped to a 256×256 square")
    check(requests.get(BASE + f"/users/{kas_id}/avatar", timeout=10).status_code == 401, "pictures need a sign-in")
    r = requests.put(BASE + "/me/avatar", headers={"Authorization": f"Bearer {kas}"}, files={"file": ("x.png", b"not an image")}, timeout=10)
    check(r.status_code == 400, "non-pictures are rejected")
    r = call("DELETE", "/me/avatar", kas)
    check(r.status_code == 200 and r.json()["avatar_version"] is None
          and call("GET", f"/users/{kas_id}/avatar", nim).status_code == 404, "remove my picture")
    requests.put(BASE + "/me/avatar", headers={"Authorization": f"Bearer {kas}"}, files={"file": ("me.png", make_png(64, 64, (60, 110, 165)))}, timeout=20)

    print("App updates")
    check(call("GET", "/app-version").json()["build"] == 0, "no app version published yet (public endpoint)")
    rel = {"build": 7, "version": "1.0.7", "download_url": "https://github.com/Prime-LK1/PrimeProjects24#downloads"}
    check(call("POST", "/app-version", "wrong", json=rel).status_code == 401, "publishing needs the release token")
    check(call("POST", "/app-version", kas, json=rel).status_code == 401, "a user's sign-in token can't publish")
    r = call("POST", "/app-version", "release-token-123", json=rel)
    check(r.status_code == 200 and r.json()["version"] == "1.0.7", "build workflow publishes a version")
    check(live_kas.wait_for(lambda e: e["type"] == "app_update" and e["build"] == 7) is not None, "connected apps are told live")
    r = call("POST", "/app-version", "release-token-123", json=dict(rel, build=6, version="1.0.6"))
    check(r.json()["build"] == 7 and call("GET", "/app-version").json()["build"] == 7, "an older build never replaces a newer one")
    check(call("POST", "/app-version", "release-token-123", json=dict(rel, download_url="javascript:alert(1)")).status_code == 400,
          "download link must be http(s)")
    check("approved" in latest_mail(data_dir, "neela@prime.lk", r"Subject: (.+)"), "approval email sent")
    r = call("POST", "/auth/login", json={"email": "neela@prime.lk", "password": "NeelaPass2026"})
    check(r.status_code == 200 and not r.json()["user"]["must_change_password"], "approved user signs in with own password")
    neela_tok, neela_id = r.json()["access_token"], neela["id"]
    check(any(x["kind"] == "main" for x in call("GET", "/conversations", neela_tok).json()), "approved user is in the main chat")
    r = call("POST", "/auth/register", json={"email": "neela@prime.lk", "full_name": "Neela Again"})
    check(r.status_code == 200 and "already have" in latest_mail(data_dir, "neela@prime.lk", r"Subject: (.+)"),
          "existing email: same answer, 'you already have an account' email")
    call("POST", "/auth/register", json={"email": "spam@prime.lk", "full_name": "Spam Bot"})
    code = latest_mail(data_dir, "spam@prime.lk", r"sign-up code is:\s+(\d{6})")
    call("POST", "/auth/register/verify", json={"email": "spam@prime.lk", "code": code, "password": "SpamPass2026"})
    spam = next(u for u in call("GET", "/users", admin).json() if u["email"] == "spam@prime.lk")
    check(call("POST", f"/users/{spam['id']}/reject", admin).status_code == 200, "administrator rejects a sign-up")
    r = call("POST", "/auth/login", json={"email": "spam@prime.lk", "password": "SpamPass2026"})
    check(r.status_code == 400, "rejected sign-up is removed")

    print("Task permissions")
    now = int(time.time() * 1000)
    task = {"title": "Neela's task", "deadline": now + 86_400_000, "assignee_ids": [kas_id]}
    me = call("GET", "/me", neela_tok).json()
    check(not me["can_create_tasks"] and not me["can_delete_tasks"], "new members have no task authorities")
    r = call("POST", "/tasks", neela_tok, json=task)
    check(r.status_code == 403 and "permission" in r.json()["message"], "member without permission cannot create tasks")
    check(call("PATCH", f"/users/{neela_id}", mgr, json={"can_create_tasks": True}).status_code == 403,
          "managers cannot grant permissions")
    r = call("PATCH", f"/users/{neela_id}", admin, json={"can_create_tasks": True})
    check(r.json()["can_create_tasks"] and not r.json()["can_delete_tasks"], "administrator grants 'create tasks'")
    r = call("POST", "/tasks", neela_tok, json=task)
    check(r.status_code == 200 and not r.json()["can_delete"], "member creates a task; can't delete it yet")
    tid = r.json()["id"]
    check(call("DELETE", f"/tasks/{tid}", neela_tok).status_code == 403, "deleting needs the 'delete tasks' authority")
    call("PATCH", f"/users/{neela_id}", admin, json={"can_delete_tasks": True})
    check(call("GET", f"/tasks/{tid}", neela_tok).json()["can_delete"], "authority shows in task detail")
    check(not call("GET", f"/tasks/{tid}", kas).json()["can_delete"], "assignee still cannot delete")
    check(call("DELETE", f"/tasks/{tid}", neela_tok).status_code == 200, "member with authority deletes own task")
    call("PATCH", f"/users/{neela_id}", admin, json={"can_create_tasks": False})
    check(call("POST", "/tasks", neela_tok, json=task).status_code == 403, "revoked authority takes effect immediately")
    r = call("PATCH", f"/users/{neela_id}", admin, json={"role": "manager"})
    check(r.json()["can_create_tasks"] and r.json()["can_delete_tasks"], "promotion to Manager gives the Manager defaults")
    check(call("PATCH", f"/users/{c['mgr_id']}", admin, json={"can_delete_tasks": False}).json()["can_delete_tasks"] is False,
          "managers' authorities can be removed too")
    t2 = call("POST", "/tasks", mgr, json=task).json()
    check(call("DELETE", f"/tasks/{t2['id']}", mgr).status_code == 403, "manager without delete authority cannot delete")
    check(call("DELETE", f"/tasks/{t2['id']}", admin).status_code == 200, "administrators can always delete")

    print("Read receipts")
    g = call("POST", "/conversations/group", mgr, json={"name": "Receipts", "member_ids": [kas_id, nim_id]}).json()
    m = call("POST", f"/conversations/{g['id']}/messages", mgr, json={"body": "Please confirm"}).json()
    r = call("GET", f"/messages/{m['id']}/receipts", mgr).json()
    check(r["seen"] == [] and {u["id"] for u in r["not_seen"]} == {kas_id, nim_id}, "nobody has seen it yet")
    time.sleep(0.05)
    call("POST", f"/conversations/{g['id']}/read", kas)
    r = call("GET", f"/messages/{m['id']}/receipts", mgr).json()
    check([s["user"]["id"] for s in r["seen"]] == [kas_id] and r["seen"][0]["seen_at"] >= m["created_at"]
          and [u["id"] for u in r["not_seen"]] == [nim_id], "seen by Kasun (with time), not yet by Nimal")
    first = r["seen"][0]["seen_at"]
    time.sleep(0.05)
    call("POST", f"/conversations/{g['id']}/read", kas)
    r = call("GET", f"/messages/{m['id']}/receipts", mgr).json()
    check(r["seen"][0]["seen_at"] == first, "seen time is the first time, not the latest visit")
    check(call("GET", f"/messages/{m['id']}/receipts", kas).status_code == 403, "only the sender sees who read it")
    check(call("GET", f"/messages/{m['id']}/receipts", admin).status_code in (200, 404), "admins may check (if they can access the chat)")
    d = call("GET", f"/conversations/{g['id']}", mgr).json()
    check(all(x["joined_at"] > 0 for x in d["members"]), "members carry joined_at for 'seen by' counts")
    call("POST", f"/conversations/{g['id']}/members", mgr, json={"user_ids": [neela_id]})
    r = call("GET", f"/messages/{m['id']}/receipts", mgr).json()
    check(all(u["id"] != neela_id for u in r["not_seen"]), "people added later aren't counted for older messages")


def start_fake_fcm(data_dir):
    """A stand-in for Google's token + FCM endpoints that records every push."""
    import http.server
    key = os.path.join(data_dir, "fcm-key.pem")
    subprocess.run(["openssl", "genrsa", "-out", key, "2048"], check=True, capture_output=True)
    sent = []

    class H(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("content-length", 0)))
            if self.path == "/token":
                out, code = {"access_token": "fake-access", "expires_in": 3600}, 200
            else:
                msg = json.loads(body)["message"]
                sent.append(msg)
                ok = self.headers.get("authorization") == "Bearer fake-access" and msg["token"] != "dead-token"
                out, code = ({"name": "ok"}, 200) if ok else ({"error": {"status": "NOT_FOUND", "message": "UNREGISTERED"}}, 404)
            data = json.dumps(out).encode()
            self.send_response(code)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    account = os.path.join(data_dir, "service-account.json")
    json.dump({"project_id": "prime-test", "client_email": "push@prime-test.iam.gserviceaccount.com",
               "private_key": open(key).read(), "token_uri": base + "/token"}, open(account, "w"))
    return {"account_file": account, "base": base, "sent": sent}


def run_push_and_qr(c, fcm):
    mgr, kas, nim = c["mgr"], c["kas"], c["nim"]
    kas_id, nim_id = c["kas_id"], c["nim_id"]
    sent = fcm["sent"]

    def wait_push(pred, timeout=5):
        end = time.time() + timeout
        while time.time() < end:
            hit = [m for m in sent if pred(m)]
            if hit:
                return hit[-1]
            time.sleep(0.05)
        return None

    print("Mobile push (Firebase)")
    call("POST", "/devices", kas, json={"platform": "android", "token": "kas-phone"})
    call("POST", "/devices", nim, json={"platform": "android", "token": "dead-token"})
    dm = call("POST", "/conversations/direct", mgr, json={"user_id": kas_id}).json()
    call("POST", f"/conversations/{dm['id']}/mute", kas, json={"muted": False})  # muted in an earlier test
    call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "Push test 1"})
    m = wait_push(lambda m: m["token"] == "kas-phone" and m["notification"]["body"] == "Push test 1")
    check(m is not None and m["notification"]["title"] == "Mala Manager" and m["data"]["conversation_id"] == dm["id"]
          and m["android"]["notification"]["tag"] == dm["id"], "new message → push to the phone (title, chat, stacked per chat)")
    phone = Live(kas + "&client=mobile")
    call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "Push test 2"})
    check(phone.wait_for(lambda e: e["type"] == "message_new" and e["message"]["body"] == "Push test 2") is not None, "open app gets it live")
    time.sleep(0.7)
    check(wait_push(lambda m: m["notification"]["body"] == "Push test 2", 0.5) is None, "no push while the app is open on the phone")
    phone.ws.close()
    time.sleep(0.3)
    call("POST", f"/conversations/{dm['id']}/mute", kas, json={"muted": True})
    call("POST", f"/conversations/{dm['id']}/messages", mgr, json={"body": "Push test 3"})
    time.sleep(0.7)
    check(wait_push(lambda m: m["notification"]["body"] == "Push test 3", 0.5) is None, "no push for muted chats")
    call("POST", f"/conversations/{dm['id']}/mute", kas, json={"muted": False})
    t = call("POST", "/tasks", mgr, json={"title": "Push task", "deadline": int(time.time() * 1000) + 86_400_000,
                                         "assignee_ids": [kas_id, nim_id]}).json()
    m = wait_push(lambda m: m["token"] == "kas-phone" and m["data"].get("task_id") == t["id"])
    check(m is not None and m["data"]["kind"] == "task_assigned" and "Push task" in m["notification"]["title"], "task assigned → push with task link")
    check(wait_push(lambda m: m["token"] == "dead-token") is not None, "push attempted to the second phone")
    n_before = len([x for x in sent if x["token"] == "dead-token"])
    call("POST", f"/tasks/{t['id']}/status", kas, json={"status": "ongoing"})
    wait_push(lambda m: m["token"] == "kas-phone" and "Ongoing" in m["notification"]["title"], 2)
    time.sleep(0.5)
    check(len([x for x in sent if x["token"] == "dead-token"]) == n_before, "phone token rejected by Google is removed")

    print("Sign in on a phone by QR")
    desk = Live(kas)
    check(call("POST", "/auth/qr", kas, json={"server": "ftp://x"}).status_code == 400, "QR needs an http(s) server address")
    r = call("POST", "/auth/qr", kas, json={"server": "http://192.168.1.25:8080/"}).json()
    check(r["url"].startswith("primeprojects24://login?server=http%3A%2F%2F192.168.1.25%3A8080&token=") and r["svg"].startswith("<?xml")
          and r["expires_at"] - int(time.time() * 1000) > 100_000, "desktop gets a QR code (SVG) for the phone's server address")
    token = r["url"].split("token=")[1]
    check(call("POST", "/auth/qr/redeem", json={"token": "nope"}).status_code == 400, "unknown code rejected")
    r2 = call("POST", "/auth/qr/redeem", json={"token": token})
    check(r2.status_code == 200 and r2.json()["user"]["id"] == kas_id and r2.json()["refresh_token"], "phone signs in as the desktop user")
    check(call("GET", "/me", r2.json()["access_token"]).json()["id"] == kas_id, "phone session works")
    check(desk.wait_for(lambda e: e["type"] == "qr_login_used") is not None, "desktop is told the code was used")
    check(call("POST", "/auth/qr/redeem", json={"token": token}).status_code == 400, "a code works only once")
    old = call("POST", "/auth/qr", kas, json={"server": "http://192.168.1.25:8080"}).json()["url"].split("token=")[1]
    call("POST", "/auth/qr", kas, json={"server": "http://192.168.1.25:8080"})
    check(call("POST", "/auth/qr/redeem", json={"token": old}).status_code == 400, "showing a new code cancels the previous one")
    r3 = call("POST", "/auth/refresh", json={"refresh_token": r2.json()["refresh_token"]})
    check(r3.status_code == 200, "phone stays signed in (session renews itself)")


def run_reports_limits_expiry(c, data_dir):
    import sqlite3
    import zipfile
    import io
    admin, mgr, kas, nim = c["admin"], c["mgr"], c["kas"], c["nim"]
    kas_id, nim_id = c["kas_id"], c["nim_id"]

    print("Reports")
    check(call("GET", "/reports/tasks", kas).status_code == 403, "members can't run reports (REPORT_MIN_ROLE=manager)")
    r = call("GET", "/reports/tasks", mgr).json()
    check(r["scope"].startswith("Tasks you") and r["summary"]["total"] == len(r["tasks"]) > 0, "manager report covers their own tasks")
    a = call("GET", "/reports/tasks", admin).json()
    check(a["scope"] == "All tasks" and a["summary"]["total"] >= r["summary"]["total"], "administrator report covers all tasks")
    s = a["summary"]
    check(s["pending"] + s["ongoing"] + s["overdue"] + s["completed"] == s["total"]
          and s["completed_on_time"] + s["completed_late"] == s["completed"], "summary adds up")
    late = [t for t in a["tasks"] if t["overdue_reason"]]
    check(late and late[0]["on_time"] is False and late[0]["days_late"] is not None, "completed-late tasks carry their overdue reason")
    o = call("GET", "/reports/tasks?overdue_only=true", admin).json()
    check(o["tasks"] and all(t["on_time"] is False for t in o["tasks"]), "filter: only overdue / late")
    k = call("GET", f"/reports/tasks?user_id={kas_id}", admin).json()
    check(all("Kasun Member" in t["assignees"] for t in k["tasks"]) and k["filters"]["Assigned to"] == "Kasun Member", "filter: assigned to a person")
    p = {x["name"]: x for x in a["people"]}
    check("Kasun Member" in p and p["Kasun Member"]["assigned"] >= 1, "per-person breakdown")
    future = int(time.time() * 1000) + 400 * 86_400_000
    check(call("GET", f"/reports/tasks?from={future}", admin).json()["summary"]["total"] == 0, "filter: deadline range")
    x = call("GET", "/reports/tasks?format=xlsx", admin)
    names = zipfile.ZipFile(io.BytesIO(x.content)).read("xl/workbook.xml").decode()
    check(x.headers["content-type"].startswith("application/vnd.openxmlformats") and all(n in names for n in ["Summary", "Tasks", "People"])
          and ".xlsx" in x.headers["content-disposition"], "Excel export with Summary / Tasks / People sheets")
    cs = requests.get(f"{BASE}/reports/tasks?format=csv&token={mgr}", timeout=10)
    check(cs.status_code == 200 and cs.text.lstrip("﻿").startswith("Title,Priority,Status"), "CSV export (also works with ?token= for downloads)")

    print("Large files: warning and deletion")
    live_mgr = Live(mgr)
    g = call("POST", "/conversations/group", mgr, json={"name": "Big files", "member_ids": [kas_id]}).json()
    f = upload(kas, "drone-video.mp4", b"\0" * (21 * 1024 * 1024)).json()
    msg = call("POST", f"/conversations/{g['id']}/messages", kas, json={"attachment_ids": [f["id"]]}).json()
    db = sqlite3.connect(os.path.join(data_dir, "prime.db"))
    now = int(time.time() * 1000)
    db.execute("UPDATE attachments SET expires_at = ? WHERE id = ?", (now + 3 * 86_400_000 - 60_000, f["id"]))
    db.commit()
    n = live_mgr.wait_for(lambda e: e["type"] == "notification_new" and e["notification"]["kind"] == "file_expiry", 8)
    check(n is not None and "drone-video.mp4" in n["notification"]["title"] and "3 days" in n["notification"]["title"]
          and n["notification"]["data"]["conversation_id"] == g["id"], "7 days before: chat members warned (in-app + push)")
    check("will be deleted" in latest_mail(data_dir, "kasun@prime.lk", r"Subject: (.+)"), "uploader also warned by email")
    time.sleep(2.5)
    kinds = [x for x in call("GET", "/notifications", mgr).json() if x["kind"] == "file_expiry"]
    check(len(kinds) == 1, "warned only once")
    db.execute("UPDATE attachments SET expires_at = ? WHERE id = ?", (now - 1000, f["id"]))
    db.commit()
    db.close()
    u = live_mgr.wait_for(lambda e: e["type"] == "message_updated" and e["message"]["id"] == msg["id"]
                          and e["message"]["attachments"][0]["expired"], 8)
    check(u is not None, "on day 30 the file is deleted and chats update live")
    check(call("GET", f"/files/{f['id']}", mgr).status_code == 410, "deleted file can no longer be downloaded")
    on_disk = [name for _, _, names in os.walk(os.path.join(data_dir, "files")) for name in names]
    check(f["id"] not in on_disk and len(on_disk) > 0, "file removed from the server disk (others kept)")

    print("Sign-in attempt limits")
    for i in range(5):
        r = call("POST", "/auth/login", json={"email": "nimal@prime.lk", "password": f"wrong{i}"})
    check(r.status_code == 400, "first failures: normal error")
    r = call("POST", "/auth/login", json={"email": "nimal@prime.lk", "password": "NimPass2027"})
    check(r.status_code == 429 and "wait 15 minutes" in r.json()["message"], "after 5 failures even the right password must wait")
    r = call("POST", "/auth/login", json={"email": "NIMAL@prime.lk ", "password": "NimPass2027"})
    check(r.status_code == 429, "can't get around it with capitals or spaces")
    check(call("POST", "/auth/login", json={"email": "mala@prime.lk", "password": "MgrPass2026"}).status_code == 200, "other people are not affected")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/debug/prime-server")

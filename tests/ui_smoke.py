#!/usr/bin/env python3
"""Smoke test of the desktop UI in Chrome against a real server with demo data.

    cargo build -p prime-server
    python3 tests/ui_smoke.py target/debug/prime-server [screenshot-dir]

Needs: pip install requests playwright  (and Google Chrome or `playwright install chromium`)
The desktop shell (tray, native notifications, downloads) is Tauri-only; in the
browser the UI uses its built-in fallbacks.
"""

import functools
import glob
import http.server
import os
import re
import subprocess
import sys
import tempfile
import threading
import time

import requests
from playwright.sync_api import sync_playwright

PORT, UI_PORT = 18090, 18091
API = f"http://127.0.0.1:{PORT}/api"
UI_DIR = os.path.join(os.path.dirname(__file__), "..", "desktop", "ui")


def call(method, path, token=None, **kw):
    r = requests.request(method, API + path, headers={"Authorization": f"Bearer {token}"} if token else {}, timeout=10, **kw)
    assert r.ok, (path, r.status_code, r.text)
    return r.json()


def otp(data_dir, email):
    safe = re.sub(r"[^A-Za-z0-9]", "_", email)
    for _ in range(50):
        files = sorted(glob.glob(os.path.join(data_dir, "dev-mail", f"*-{safe}.txt")))
        if files:
            return re.search(r"password:\s+(\S+)", open(files[-1]).read()).group(1)
        time.sleep(0.1)
    raise RuntimeError("no mail")


def activate(data_dir, email, pw):
    t = call("POST", "/auth/login", json={"email": email, "password": otp(data_dir, email)})
    return call("POST", "/auth/change-password", t["access_token"], json={"current_password": otp(data_dir, email), "new_password": pw})["access_token"]


def noise_png(w, h):
    """A picture that doesn't compress, so it takes a while to load."""
    return make_png(w, h, None)


def make_png(w, h, rgb):
    import struct, zlib
    raw = b"".join(b"\x00" + (bytes(rgb) * w if rgb else os.urandom(3 * w)) for _ in range(h))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + \
        chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def seed(data_dir):
    boss = activate(data_dir, "boss@prime.lk", "BossPass2026")
    ids = {}
    for email, name, role in [("mala@prime.lk", "Mala Perera", "manager"), ("kasun@prime.lk", "Kasun Silva", "member"),
                              ("nimal@prime.lk", "Nimal Fernando", "member"), ("sam@prime.lk", "Samanthi Jay", "member"),
                              ("new@prime.lk", "Ruwan New", "member")]:
        ids[email] = call("POST", "/users", boss, json={"email": email, "full_name": name, "role": role})["user"]["id"]
    mgr = activate(data_dir, "mala@prime.lk", "MgrPass2026")
    kas = activate(data_dir, "kasun@prime.lk", "KasPass2026")
    nim = activate(data_dir, "nimal@prime.lk", "NimPass2026")
    sam = activate(data_dir, "sam@prime.lk", "SamPass2026")
    requests.put(API + "/me/avatar", headers={"Authorization": f"Bearer {kas}"}, files={"file": ("kasun.png", make_png(120, 120, (58, 110, 165)))})
    now = int(time.time() * 1000)
    day = 86_400_000
    t1 = call("POST", "/tasks", mgr, json={"title": "Prepare Q1 site budget", "description": "Collect quotes from the three suppliers and draft the budget sheet.\nShare with finance by Friday.",
                                          "priority": "high", "deadline": now + 3 * day, "assignee_ids": [ids["kasun@prime.lk"], ids["nimal@prime.lk"]], "watcher_ids": [ids["sam@prime.lk"]]})
    call("POST", f"/tasks/{t1['id']}/status", kas, json={"status": "ongoing"})
    call("POST", f"/conversations/{t1['conversation_id']}/messages", sam, json={"body": "I have last year's figures if you need them."})
    call("POST", f"/conversations/{t1['conversation_id']}/messages", kas, json={"body": "Yes please, send them over 👍"})
    f = requests.post(API + "/files", headers={"Authorization": f"Bearer {kas}"}, files={"file": ("supplier-quotes.pdf", b"%PDF-1.4 demo")}).json()
    call("POST", f"/tasks/{t1['id']}/attachments", kas, json={"attachment_ids": [f["id"]]})
    call("POST", "/tasks", mgr, json={"title": "Safety inspection — Block B", "priority": "urgent", "deadline": now + 1500,
                                      "assignee_ids": [ids["kasun@prime.lk"]]})
    call("POST", "/tasks", mgr, json={"title": "Update client contact list", "priority": "low", "deadline": now + 10 * day,
                                      "assignee_ids": [ids["nimal@prime.lk"]], "watcher_ids": [ids["kasun@prime.lk"]]})
    t4 = call("POST", "/tasks", mgr, json={"title": "Order office supplies", "deadline": now + 2 * day, "assignee_ids": [ids["kasun@prime.lk"]]})
    call("POST", f"/tasks/{t4['id']}/status", kas, json={"status": "completed"})
    main = next(c for c in call("GET", "/conversations", kas) if c["kind"] == "main")
    call("POST", f"/conversations/{main['id']}/messages", mgr, json={"body": "Good morning everyone! Weekly meeting moved to 10:30."})
    call("POST", f"/conversations/{main['id']}/messages", kas, json={"body": "Noted, thanks Mala."})
    dm = call("POST", "/conversations/direct", kas, json={"user_id": ids["mala@prime.lk"]})
    call("POST", f"/conversations/{dm['id']}/messages", kas, json={"body": "Hi Mala, the budget draft is almost ready."})
    team = call("POST", "/conversations/group", sam, json={"name": "Site team", "member_ids": [ids["mala@prime.lk"], ids["kasun@prime.lk"]]})
    for i in range(14):   # a long chat with pictures near the end
        pic = []
        if i >= 8:
            pic = [requests.post(API + "/files", headers={"Authorization": f"Bearer {kas}"}, files={"file": (f"site-{i}.png", noise_png(300, 400))}).json()["id"]]
        call("POST", f"/conversations/{team['id']}/messages", kas, json={"body": "Newest message" if i == 13 else f"Site update {i}", "attachment_ids": pic})
    time.sleep(2.5)  # let the scheduler mark the inspection task overdue
    return {"kasun_dm": dm["id"], "kas_token": kas, "boss_token": boss, "main": main["id"], "team": team["id"], "nim_token": nim, "data_dir": data_dir}


def latest_code(data_dir, email):
    safe = re.sub(r"[^A-Za-z0-9]", "_", email)
    for _ in range(50):
        files = sorted(glob.glob(os.path.join(data_dir, "dev-mail", f"*-{safe}.txt")))
        if files:
            m = re.search(r"code is:\s+(\d{6})", open(files[-1]).read())
            if m:
                return m.group(1)
        time.sleep(0.1)
    raise RuntimeError("no code mail")


def main(server_bin, shots):
    os.makedirs(shots, exist_ok=True)
    data_dir = tempfile.mkdtemp(prefix="prime-ui-")
    env = dict(os.environ, DATA_DIR=data_dir, BIND_ADDR=f"127.0.0.1:{PORT}", JWT_SECRET="ui-test-secret-ui-test-secret-1234567",
               SUPER_ADMIN_EMAIL="boss@prime.lk", SUPER_ADMIN_NAME="Prime Boss", SCHEDULER_INTERVAL_SECS="1", RUST_LOG="warn",
               SIGNUP_MODE="approval", ALLOWED_EMAIL_DOMAINS="prime.lk", APP_RELEASE_TOKEN="ui-release-token")
    env.pop("SMTP_HOST", None)
    server = subprocess.Popen([server_bin], env=env)
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=UI_DIR)
    handler.log_message = lambda *a: None
    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", UI_PORT), handler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    errors = []
    try:
        for _ in range(100):
            try:
                requests.get(API + "/health", timeout=1)
                break
            except requests.ConnectionError:
                time.sleep(0.1)
        ctx_data = seed(data_dir)
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path="/usr/bin/google-chrome" if os.path.exists("/usr/bin/google-chrome") else None)
            page = browser.new_page(viewport={"width": 1366, "height": 820})
            page.on("console", lambda m: m.type == "error" and errors.append(m.text))
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.add_init_script(f"localStorage.setItem('pp24.devServer', 'http://127.0.0.1:{PORT}'); localStorage.setItem('pp24.notify', 'off'); localStorage.setItem('pp24.devBuild', '5');")
            page.goto(f"http://127.0.0.1:{UI_PORT}/index.html")
            try:
                run_ui(page, shots, ctx_data)
            except Exception:
                page.screenshot(path=f"{shots}/FAILED.png")
                print("console errors:", errors)
                raise
            browser.close()
    finally:
        server.terminate()
        httpd.shutdown()
    # "Failed to load resource" = an HTTP error the UI handled (e.g. the deliberate wrong password).
    noise = [e for e in errors if "favicon" not in e and "Failed to load resource" not in e]
    assert not noise, "console errors:\n" + "\n".join(noise)
    print("\nUI smoke test passed, no console errors. Screenshots in", shots)


def run_ui(page, shots, ctx_data):
    if True:
        if True:

            page.wait_for_selector(".auth-card")
            page.screenshot(path=f"{shots}/01-login.png")

            # self-registration (approval mode, company domain only)
            assert page.locator("text=Server settings").count() == 0 and page.locator("text=administrator creates").count() == 0
            page.click("button:has-text('Create an account')")
            page.fill("input[autocomplete=name]", "Ruwan Signup")
            page.fill("input[type=email]", "ruwan@gmail.com")
            page.click("button:has-text('Email me a code')")
            page.wait_for_selector(".error-text:has-text('@prime.lk')")
            page.fill("input[type=email]", "ruwan.s@prime.lk")
            page.click("button:has-text('Email me a code')")
            page.wait_for_selector("input[autocomplete=one-time-code]")
            code = latest_code(ctx_data["data_dir"], "ruwan.s@prime.lk")
            page.fill("input[autocomplete=one-time-code]", code)
            page.fill("input[autocomplete=new-password] >> nth=0", "RuwanPass2026")
            page.fill("input[autocomplete=new-password] >> nth=1", "RuwanPass2026")
            page.click("button:has-text('Create account')")
            page.wait_for_selector(".auth-card:has-text('administrator needs to approve')")
            page.screenshot(path=f"{shots}/01b-signup-pending.png")
            page.click("button:has-text('Back to sign in')")
            page.wait_for_selector("button:has-text('Create an account')")
            print("  ok  sign-up with email code; waits for approval")
            page.fill("input[type=email]", "mala@prime.lk")
            page.fill("input[type=password]", "wrong")
            page.click("button[type=submit]")
            page.wait_for_selector(".error-text:has-text('Incorrect')")
            page.fill("input[type=password]", "MgrPass2026")
            page.click("button[type=submit]")
            page.wait_for_selector(".nav")
            page.wait_for_selector(".list-item .title:has-text('Prepare Q1 site budget')")
            assert page.locator(".pane-list .list-item").count() == 4, "manager sees her 4 tasks"
            page.click(".list-item:has-text('Prepare Q1 site budget')")
            page.wait_for_selector(".task-head h1:has-text('Prepare Q1 site budget')")
            page.wait_for_selector(".bubble:has-text('last year')")
            page.wait_for_selector(".task-files .file:has-text('supplier-quotes.pdf')")
            page.screenshot(path=f"{shots}/02-task-detail.png")
            print("  ok  login, task list and task detail with chat and files")

            # the session is kept: reopening the app goes straight in
            page.reload()
            page.wait_for_selector(".nav")
            assert page.locator(".auth-card").count() == 0
            print("  ok  stays signed in after reopening the app")

            # overdue task → completing requires a reason
            page.click(".list-item:has-text('Safety inspection')")
            page.wait_for_selector(".task-head .status.overdue")
            page.click("button:has-text('Mark completed')")
            page.wait_for_selector(".modal:has-text('reason required')")
            page.click(".modal button:has-text('Complete task')")
            page.wait_for_selector(".toast.error:has-text('reason')")
            page.fill(".modal textarea", "Inspector was only available today")
            page.click(".modal button:has-text('Complete task')")
            page.wait_for_selector(".task-head .status.completed")
            page.wait_for_selector(".reason-box:has-text('Inspector was only available today')")
            print("  ok  overdue completion requires a reason")

            # new task via the form
            page.click("button:has-text('New task')")
            page.fill(".modal label:has-text('Title') input", "Prepare tender documents")
            page.fill(".modal label:has-text('Assign to') input", "Nimal")
            page.click(".picker .opt:has-text('Nimal Fernando')")
            page.click(".modal label:has-text('Description') textarea")
            page.keyboard.type("Ask @Sam")
            page.wait_for_timeout(300)
            assert page.locator(".mention-box .opt").count() == 0   # Samanthi isn't on this task
            page.keyboard.press("Control+A")
            page.keyboard.type("Coordinate with @Nim")
            page.wait_for_selector(".mention-box .opt:has-text('Nimal Fernando')")
            mb, dt = page.locator(".modal .mention-box:not(.hidden)").bounding_box(), page.locator(".modal label:has-text('Description') textarea").bounding_box()
            assert mb["y"] >= 0 and abs(mb["y"] - (dt["y"] + dt["height"])) < 20, (mb, dt)   # just below the description box
            page.keyboard.press("Enter")
            # checklist: Enter adds the next line, Backspace on an empty line removes it, a pasted list becomes items
            page.click(".modal .check-editor button:has-text('Add item')")
            page.keyboard.type("Get the drawings")
            page.keyboard.press("Enter")
            page.keyboard.type("Price the steel")
            page.keyboard.press("Enter")
            assert page.locator(".modal .check-row").count() == 3
            page.keyboard.press("Backspace")
            assert page.locator(".modal .check-row").count() == 2
            page.keyboard.press("Enter")
            page.evaluate("""() => { const dt = new DataTransfer(); dt.setData('text', '- Sign the forms\\n2. Submit to client\\n');
                document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); }""")
            vals = page.eval_on_selector_all(".modal .check-row input", "els => els.map(e => e.value)")
            assert vals == ["Get the drawings", "Price the steel", "Sign the forms", "Submit to client"], vals
            # files: picked with the button, and dropped on the form
            page.set_input_files(".modal input[type=file]", files=[{"name": "tender-brief.pdf", "mimeType": "application/pdf", "buffer": b"%PDF-1.4 brief"}])
            page.evaluate("""() => {
                const dt = new DataTransfer(); dt.items.add(new File(['dropped'], 'site-plan.txt', { type: 'text/plain' }));
                window.__dt = dt;
                document.querySelector('.modal .drop-target').dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true }));
            }""")
            page.wait_for_selector(".modal .drop-target.dragging .drop-zone")
            page.screenshot(path=f"{shots}/03c-new-task-drop.png")
            page.evaluate("() => document.querySelector('.modal .drop-target').dispatchEvent(new DragEvent('drop', { dataTransfer: window.__dt, bubbles: true, cancelable: true }))")
            page.wait_for_selector(".modal .pending-file.done:has-text('tender-brief.pdf')")
            page.wait_for_selector(".modal .pending-file.done:has-text('site-plan.txt')")
            page.screenshot(path=f"{shots}/03-new-task.png")
            page.click(".modal button:has-text('Create task')")
            page.wait_for_selector(".task-head h1:text-is('Prepare tender documents')")
            page.wait_for_selector(".task-files .file:has-text('tender-brief.pdf')")
            page.wait_for_selector(".task-files .file:has-text('site-plan.txt')")
            page.wait_for_selector(".task-chat .msg.mine .file:has-text('tender-brief.pdf')")
            print("  ok  files attached while creating a task (button and drag & drop)")
            # tick one; another person's tick arrives live; untick; list shows the count
            assert page.locator(".checklist .check-item").count() == 4
            page.click(".check-item:has-text('Get the drawings') input")
            page.wait_for_selector(".check-item.done:has-text('Get the drawings') .by:has-text('Mala Perera')")
            page.wait_for_selector(".list-item:has-text('Prepare tender documents') .check-count:has-text('1/4')")
            tid = page.url.split("/")[-1]
            items = call("GET", f"/tasks/{tid}", ctx_data["nim_token"])["checklist"]
            assert [i["done"] for i in items] == [True, False, False, False], items
            call("POST", f"/tasks/{tid}/checklist/{items[1]['id']}", ctx_data["nim_token"], json={"done": True})
            page.wait_for_selector(".check-item.done:has-text('Price the steel') .by:has-text('Nimal Fernando')")
            page.wait_for_selector(".section-title:has-text('Checklist (2/4)')")
            page.wait_for_timeout(500)
            page.screenshot(path=f"{shots}/03d-task-checklist.png")
            page.click(".check-item:has-text('Price the steel') label .text")
            page.wait_for_selector(".check-item:not(.done):has-text('Price the steel')")
            page.wait_for_timeout(700)
            assert page.locator(".check-item.done").count() == 1
            # edit: rename keeps the tick, remove one, add one
            page.click(".task-head button[title=More]")
            page.click(".menu button:has-text('Edit task')")
            page.fill(".modal .check-row >> nth=0 >> input", "Get the latest drawings")
            page.click(".modal .check-row:nth-child(4) button[title='Remove item']")
            page.click(".modal .check-editor button:has-text('Add item')")
            page.keyboard.type("Email the client")
            page.click(".modal button:has-text('Save')")
            page.wait_for_selector(".check-item.done:has-text('Get the latest drawings')")
            page.wait_for_selector(".check-item:has-text('Email the client')")
            texts = page.locator(".check-item .text").all_inner_texts()
            assert texts == ["Get the latest drawings", "Price the steel", "Sign the forms", "Email the client"], texts
            print("  ok  checklist: create, paste a list, tick / untick, live ticks from others, edit, count in the list")
            page.wait_for_selector(".pre a.mention:text-is('@Nimal Fernando')")
            print("  ok  create task from the form")
            page.click(".people .person.profile-link:has-text('Nimal Fernando')")
            page.wait_for_selector(".modal:has-text('Profile'):has-text('nimal@prime.lk')")
            page.keyboard.press("Escape")
            page.wait_for_selector(".modal", state="detached")
            print("  ok  task assignee names open the profile card")

            # live: an admin adds a user while the manager is signed in → pickers know them without re-login
            call("POST", "/users", ctx_data["boss_token"], json={"email": "dilan@prime.lk", "full_name": "Dilan Latecomer", "role": "member"})
            time.sleep(1.0)
            page.click("button:has-text('New task')")
            page.fill(".modal label:has-text('Assign to') input", "Dilan")
            page.wait_for_selector(".picker .opt:has-text('Dilan Latecomer')", timeout=5000)
            page.keyboard.press("Escape")
            page.wait_for_selector(".modal", state="detached")
            print("  ok  a user added during the session appears in pickers without signing in again")

            # live: the build workflow publishes a newer app build → "Update available" appears
            assert page.locator(".update-box").count() == 0
            r = requests.post(API + "/app-version", headers={"Authorization": "Bearer ui-release-token"}, timeout=10,
                              json={"build": 6, "version": "1.0.6", "download_url": "https://github.com/Prime-LK1/PrimeProjects24#downloads"})
            assert r.status_code == 200, r.text
            page.wait_for_selector(".update-box:has-text('Version 1.0.6')", timeout=5000)
            page.screenshot(path=f"{shots}/03b-update-available.png")
            print("  ok  a new app build shows 'Update available' live")

            # live: Kasun posts in the DM → manager's chat list updates without reload
            page.click(".nav a[data-route=chats]")
            page.wait_for_selector(".list-item:has-text('Kasun Silva')")
            # online status: Kasun has no app open → "Last seen …"; he connects → "Active now"
            page.click(".list-item:has-text('Kasun Silva')")
            page.wait_for_selector(".chat-head:has-text('Direct chat')")   # never had an app open yet
            import websocket as _ws
            kas_ws = _ws.create_connection(f"ws://127.0.0.1:{PORT}/api/ws?token={ctx_data['kas_token']}", timeout=10)
            page.wait_for_selector(".chat-head .presence.on:has-text('Active now')")
            page.wait_for_selector(".chat-head .online-dot")
            page.locator(".chat-head").screenshot(path=f"{shots}/05f-online.png")
            kas_ws.close()
            page.wait_for_selector(".chat-head .presence:has-text('Last seen just now')")
            print("  ok  chat header shows Active now / Last seen, live")
            call("POST", f"/conversations/{ctx_data['kasun_dm']}/messages", ctx_data["kas_token"], json={"body": "Sent you the draft just now."})
            page.wait_for_selector(".list-item:has-text('Sent you the draft just now.')")
            page.click(".list-item:has-text('Kasun Silva')")
            page.wait_for_selector(".bubble:has-text('Sent you the draft')")
            call("POST", f"/conversations/{ctx_data['kasun_dm']}/messages", ctx_data["kas_token"],
                 json={"body": "Budget sheet: https://example.com/q1-budget.xlsx."})
            page.wait_for_selector(".bubble a.ext-link[href='https://example.com/q1-budget.xlsx']")
            print("  ok  links in messages are clickable")
            page.fill(".composer textarea", "Thanks Kasun, reviewing now.")
            page.keyboard.press("Enter")
            page.wait_for_selector(".msg.mine .bubble:has-text('reviewing now')")

            # reactions: click a message → emoji bar; react; click my chip again → removed
            page.click(".bubble:has-text('Sent you the draft just now.') .body")
            page.wait_for_selector(".react-bar")
            page.click(".react-bar button:has-text('👍')")
            page.wait_for_selector(".msg:has-text('Sent you the draft just now.') .react-chip.mine:has-text('👍')")
            # someone else reacts to my message → appears live; their chip shows who reacted
            mine_id = next(m["id"] for m in call("GET", f"/conversations/{ctx_data['kasun_dm']}/messages", ctx_data["kas_token"]) if "reviewing now" in m["body"])
            call("PUT", f"/messages/{mine_id}/reaction", ctx_data["kas_token"], json={"emoji": "😂"})
            page.wait_for_selector(".msg.mine:has-text('reviewing now') .react-chip:has-text('😂')")
            page.screenshot(path=f"{shots}/05b-reactions.png")
            page.click(".msg.mine:has-text('reviewing now') .react-chip:has-text('😂')")
            page.wait_for_selector(".modal:has-text('Reactions'):has-text('Kasun Silva')")
            page.keyboard.press("Escape")
            page.click(".msg:has-text('Sent you the draft just now.') .react-chip.mine")
            page.wait_for_selector(".msg:has-text('Sent you the draft just now.') .react-chip", state="detached")
            print("  ok  emoji reactions: add, see who reacted, remove mine")

            # reply + @mention: tap a message → Reply; type @Kas → pick; send → quote + clickable mention
            page.click(".bubble:has-text('Sent you the draft just now.') .body")
            page.click(".react-bar button.reply")
            page.wait_for_selector(".reply-banner:has-text('Replying to Kasun Silva'):has-text('Sent you the draft')")
            page.click(".composer textarea")
            page.keyboard.type("Will check it, @Kas")
            page.wait_for_selector(".mention-box .opt:has-text('Kasun Silva')")
            page.screenshot(path=f"{shots}/05c2-mention-box.png")
            box, ta = page.locator(".mention-box:not(.hidden)").bounding_box(), page.locator(".composer textarea").bounding_box()
            # the list must be on screen, just above the message box
            assert box["y"] >= 0 and abs((box["y"] + box["height"]) - ta["y"]) < 20 and abs(box["x"] - ta["x"]) < 80, (box, ta)
            page.keyboard.press("Enter")   # picks the suggestion (doesn't send)
            assert page.input_value(".composer textarea") == "Will check it, @Kasun Silva "
            page.keyboard.type("thanks")
            page.keyboard.press("Enter")   # sends
            page.wait_for_selector(".msg.mine:has-text('Will check it') .quote:has-text('Sent you the draft just now.')")
            page.wait_for_selector(".msg.mine:has-text('Will check it') a.mention:text-is('@Kasun Silva')")
            assert page.locator(".reply-banner.hidden").count() == 1
            notes = call("GET", "/notifications", ctx_data["kas_token"])
            assert any(n["kind"] == "mention" and "@Kasun Silva" in n["body"] for n in notes), notes
            page.screenshot(path=f"{shots}/05d-reply-mention.png")
            page.click(".msg.mine:has-text('Will check it') .quote")
            page.wait_for_selector(".msg.flash:has-text('Sent you the draft just now.')")
            page.click(".msg.mine:has-text('Will check it') a.mention")
            page.wait_for_selector(".modal:has-text('Profile'):has-text('Kasun Silva'):has-text('kasun@prime.lk')")
            page.wait_for_selector(".modal .profile-card .avatar.xxl.has-pic")
            page.screenshot(path=f"{shots}/05e-profile-card.png")
            page.click(".modal button:has-text('Message')")
            page.wait_for_selector(".modal", state="detached")
            print("  ok  reply with a quote; @mention picked from the list, notified, opens the profile card")

            # forward: tap a message → Forward; pick the main chat + a person with no chat yet
            page.click(".nav a[data-route=chats]")
            page.click(".list-item:has-text('Kasun Silva')")
            page.click(".bubble:has-text('Sent you the draft just now.') .body")
            page.click(".react-bar button.fwd")
            page.wait_for_selector(".modal:has-text('Forward message') .fwd-preview:has-text('Sent you the draft just now.')")
            page.click(".fwd-row:has-text('Prime — Main chat')")
            page.fill(".modal input.input", "Samanthi")
            page.wait_for_selector(".fwd-row:has-text('Samanthi')")
            people = page.locator(".fwd-head:has-text('People')").count()
            page.click(".fwd-row:has-text('Samanthi')")
            page.fill(".modal input.input", "")
            assert page.locator(".modal:has-text('2 selected')").count() == 1
            page.screenshot(path=f"{shots}/05g-forward.png")
            page.click(".modal button:has-text('Forward')")
            page.wait_for_selector(".toast:has-text('Forwarded to 2 chats')")
            page.click(".list-item:has-text('Prime — Main chat')")
            page.wait_for_selector(".msg.mine:has-text('Sent you the draft just now.') .fwd-label:has-text('Forwarded')")
            print(f"  ok  forward a message to a chat and to a person (new direct chat: {bool(people)})")
            page.click(".list-item:has-text('Kasun Silva')")
            page.wait_for_selector(".bubble:has-text('Sent you the draft just now.')")

            # hovering a message must not resize or move it (the action buttons keep their space)
            sel = ".msg:not(.mine):has-text('Sent you the draft just now.') .bubble"
            page.mouse.move(5, 5)
            page.wait_for_timeout(200)
            before = page.locator(sel).bounding_box()
            reserved = page.locator(".msg:not(.mine):has-text('Sent you the draft just now.') .msg-actions").bounding_box()
            assert reserved and reserved["width"] > 40, reserved   # space kept even when hidden
            page.hover(sel)
            page.wait_for_timeout(200)
            after = page.locator(sel).bounding_box()
            assert before == after, (before, after)
            assert page.locator(".msg:not(.mine):has-text('Sent you the draft just now.') .msg-actions").is_visible()
            print("  ok  hovering a message doesn't resize it")

            # right-click menu: reactions + Reply / Forward / Copy; Delete only on my own messages
            page.click(".bubble:has-text('Sent you the draft just now.') .body", button="right")
            page.wait_for_selector(".menu.ctx .ctx-reacts button:has-text('🤔')")
            labels = page.locator(".menu.ctx > button").all_inner_texts()
            assert labels == ["Reply", "Forward", "Copy text"], labels
            page.screenshot(path=f"{shots}/05h-context-menu.png")
            page.click(".menu.ctx .ctx-reacts button:has-text('🤔')")
            page.wait_for_selector(".msg:has-text('Sent you the draft just now.') .react-chip.mine:has-text('🤔')")
            page.click(".bubble:has-text('Sent you the draft just now.') .body", button="right")
            page.click(".menu.ctx > button:has-text('Reply')")
            page.wait_for_selector(".reply-banner:not(.hidden):has-text('Replying to Kasun Silva')")
            page.keyboard.press("Escape")
            page.fill(".composer textarea", "Oops, wrong chat")
            page.keyboard.press("Enter")
            page.wait_for_selector(".msg.mine .bubble:has-text('Oops, wrong chat')")
            page.click(".msg.mine .bubble:has-text('Oops, wrong chat') .body", button="right")
            labels = page.locator(".menu.ctx > button").all_inner_texts()
            assert labels == ["Reply", "Forward", "Copy text", "Seen by…", "Edit", "Delete"], labels
            page.click(".menu.ctx > button:has-text('Delete')")
            page.click(".modal button:has-text('Delete')")
            page.wait_for_selector(".bubble.deleted")
            page.keyboard.press("Escape")
            assert page.locator(".menu.ctx").count() == 0
            print("  ok  right-click menu: react, reply, forward, copy, delete")

            # names and pictures open the profile card: header name, message avatar, task people
            page.click(".chat-head h2 .profile-link")
            page.wait_for_selector(".modal:has-text('Profile'):has-text('kasun@prime.lk')")
            page.keyboard.press("Escape")
            page.click(".msg:not(.mine) .avatar.profile-link >> nth=0")
            page.wait_for_selector(".modal:has-text('Profile'):has-text('kasun@prime.lk')")
            page.keyboard.press("Escape")
            page.wait_for_selector(".modal", state="detached")
            assert page.locator(".list-item.conv .avatar.cv").count() > 0
            size = page.locator(".list-item.conv .avatar.cv >> nth=0").bounding_box()
            assert size["width"] >= 46, size
            fs = page.eval_on_selector(".bubble .body", "e => parseFloat(getComputedStyle(e).fontSize)")
            assert fs >= 15, fs
            print("  ok  names/pictures open profiles; bigger chat list pictures and message text")
            page.set_input_files(".composer input[type=file]", files=[{"name": "site-photo.png", "mimeType": "image/png",
                                 "buffer": open(os.path.join(UI_DIR, "img", "icon.png"), "rb").read()}])
            page.wait_for_selector(".pending-file.done:has-text('✓ Uploaded')")
            page.locator(".composer").screenshot(path=f"{shots}/05c-upload-done.png")
            page.click(".composer button[title=Send]")
            page.wait_for_selector(".msg.mine img.thumb")
            page.wait_for_function("[...document.querySelectorAll('img.thumb')].every(i => i.complete && i.naturalWidth > 0)")
            page.screenshot(path=f"{shots}/04-chat.png")
            print("  ok  live message, send text, upload and show image")

            # drag & drop: dropping files from the computer onto the chat attaches them
            page.evaluate("""() => {
                const dt = new DataTransfer();
                const big = new Uint8Array(6 * 1024 * 1024).map((_, i) => i % 251);
                dt.items.add(new File([big], 'site-survey.bin', { type: 'application/octet-stream' }));
                dt.items.add(new File(['hello from a drop'], 'notes.txt', { type: 'text/plain' }));
                window.__dt = dt;
                document.querySelector('.chat').dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true }));
            }""")
            page.wait_for_selector(".chat.dragging .drop-zone:has-text('Drop files to attach')")
            page.screenshot(path=f"{shots}/05i-drop-zone.png")
            page.evaluate("() => document.querySelector('.messages').dispatchEvent(new DragEvent('drop', { dataTransfer: window.__dt, bubbles: true, cancelable: true }))")
            assert page.locator(".chat.dragging").count() == 0
            page.wait_for_selector(".pending-file.done:has-text('site-survey.bin')")
            page.wait_for_selector(".pending-file.done:has-text('notes.txt')")
            page.click(".composer button[title=Send]")
            page.wait_for_selector(".msg.mine .file[data-att]:has-text('site-survey.bin')")
            # a file dropped outside a chat is ignored (the app is not replaced by the file)
            prevented = page.evaluate("""() => {
                const dt = new DataTransfer(); dt.items.add(new File(['x'], 'stray.txt'));
                const ev = new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true });
                document.querySelector('.sidebar, nav, aside').dispatchEvent(ev); return ev.defaultPrevented; }""")
            assert prevented
            print("  ok  drag & drop files onto a chat attaches them; drops elsewhere are ignored")

            # download progress: slow the network so the bar is visible, cancel once, then finish
            cdp = page.context.new_cdp_session(page)
            cdp.send("Network.enable")
            cdp.send("Network.emulateNetworkConditions", {"offline": False, "latency": 0,
                     "downloadThroughput": 1024 * 1024, "uploadThroughput": -1})
            card = ".msg.mine .file[data-att]:has-text('site-survey.bin')"
            page.click(f"{card} button[title=Download]")
            page.wait_for_selector(".toast.download:has-text('site-survey.bin') .dl-text:has-text('%')")
            page.wait_for_selector(f"{card} .dl .progress")
            page.wait_for_function("""() => { const b = document.querySelector('.toast.download .progress > div');
                return b && parseFloat(b.style.width) > 0; }""")
            page.screenshot(path=f"{shots}/05j-download-progress.png")
            page.click(f"{card} button[title=Download]")              # second click: no duplicate download
            page.wait_for_selector(".toast:has-text('is already downloading')")
            assert page.locator(".toast.download").count() == 1
            page.click(".toast.download button:has-text('Cancel')")
            page.wait_for_selector(".toast:has-text('cancelled')")
            page.wait_for_selector(f"{card} .dl", state="detached")
            cdp.send("Network.emulateNetworkConditions", {"offline": False, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1})
            with page.expect_download() as dl:
                page.click(f"{card} button[title=Download]")
            got = dl.value
            assert got.suggested_filename == "site-survey.bin", got.suggested_filename
            assert os.path.getsize(got.path()) == 6 * 1024 * 1024
            page.wait_for_selector(".toast:has-text('Downloaded site-survey.bin')")
            assert page.locator(".toast.download").count() == 0
            print("  ok  download progress bar (toast + file card), cancel, no duplicates, complete file")

            # read receipts: Kasun reads → my ticks turn blue live; Message info lists him
            assert page.locator(".msg.mine .ticks.all").count() == 0, "not seen yet"
            call("POST", f"/conversations/{ctx_data['kasun_dm']}/read", ctx_data["kas_token"])
            page.wait_for_selector(".msg.mine .ticks.all")
            page.wait_for_selector("button.seen:has-text('Seen')")
            page.locator(".msg.mine .ticks").last.click()
            page.wait_for_selector(".modal:has-text('Message info') :text('Kasun Silva')")
            page.screenshot(path=f"{shots}/04b-message-info.png")
            page.keyboard.press("Escape")
            print("  ok  seen ticks update live; message info shows who saw it")

            # picture download: one progress bar that grows, never a pile of them
            cdp.send("Network.emulateNetworkConditions", {"offline": False, "latency": 0, "downloadThroughput": 1024 * 1024, "uploadThroughput": -1})
            noisy = ".msg .img-file:has(img[alt='noisy.png'])"
            call("POST", f"/conversations/{ctx_data['kasun_dm']}/messages", ctx_data["kas_token"], json={"body": "", "attachment_ids": [
                requests.post(API + "/files", headers={"Authorization": f"Bearer {ctx_data['kas_token']}"}, files={"file": ("noisy.png", noise_png(1000, 800))}).json()["id"]]})
            page.wait_for_selector(noisy)
            page.wait_for_function("() => { const i = document.querySelector(\"img[alt='noisy.png']\"); return i.complete && i.naturalWidth > 0; }", timeout=20000)
            page.click(f"{noisy} img")
            seen = set()
            for _ in range(12):
                page.wait_for_timeout(100)
                n = page.locator(f"{noisy} .dl").count()
                assert n <= 1, f"{n} progress bars on one picture"
                if n:
                    seen.add(page.locator(f"{noisy} .dl-text").inner_text())
            assert len(seen) >= 3, seen
            page.locator(noisy).screenshot(path=f"{shots}/05k-picture-progress.png")
            page.click(".toast.download button:has-text('Cancel')")
            page.wait_for_selector(f"{noisy} .dl", state="detached")
            print("  ok  picture download shows a single progress bar")

            # opening a chat lands on the newest message even when its pictures load late
            page.click(".nav a[data-route=tasks]")
            page.click(".nav a[data-route=chats]")
            page.click(".list-item:has-text('Site team')")
            gap = "() => { const m = document.querySelector('.messages'); return m.scrollHeight - m.scrollTop - m.clientHeight; }"
            page.wait_for_selector(".bubble:has-text('Newest message')")
            page.wait_for_function("() => [...document.querySelectorAll('.messages img.thumb')].slice(-3).every(i => i.complete && i.naturalWidth > 0)", timeout=20000)
            page.wait_for_timeout(300)
            assert page.evaluate(gap) < 3, page.evaluate(gap)
            page.screenshot(path=f"{shots}/05l-opened-at-bottom.png")
            cdp.send("Network.emulateNetworkConditions", {"offline": False, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1})
            # …but reading older messages isn't interrupted by a new one
            page.hover(".messages")
            page.mouse.wheel(0, -900)
            page.wait_for_timeout(300)
            top = page.evaluate("() => document.querySelector('.messages').scrollTop")
            call("POST", f"/conversations/{ctx_data['team']}/messages", ctx_data["kas_token"], json={"body": "One more while you read"})
            page.wait_for_selector(".bubble:has-text('One more while you read')", state="attached")
            page.wait_for_timeout(300)
            now_top = page.evaluate("() => document.querySelector('.messages').scrollTop")
            assert abs(now_top - top) < 3, (top, now_top)
            page.mouse.wheel(0, 20000)
            page.wait_for_timeout(200)
            call("POST", f"/conversations/{ctx_data['team']}/messages", ctx_data["kas_token"], json={"body": "And the last one"})
            page.wait_for_selector(".bubble:has-text('And the last one')")
            page.wait_for_timeout(300)
            assert page.evaluate(gap) < 3, page.evaluate(gap)
            print("  ok  chats open at the newest message; scrolling up is respected; new messages follow at the end")
            page.click(".list-item:has-text('Kasun Silva')")
            page.wait_for_selector(".bubble:has-text('Sent you the draft just now.')")

            # dark theme
            page.click(".nav .me button")
            page.wait_for_function("document.documentElement.dataset.theme === 'dark'")
            page.click(".list-item:has-text('Site team')")
            page.wait_for_selector(".sys:has-text('created the group')")
            page.screenshot(path=f"{shots}/05-chat-dark.png")
            page.click(".nav a[data-route=tasks]")
            page.click(".list-item:has-text('Prepare Q1 site budget')")
            page.wait_for_selector(".bubble:has-text('last year')")
            page.screenshot(path=f"{shots}/06-task-dark.png")
            print("  ok  dark theme")

            page.click(".nav a[data-route=users]")
            page.wait_for_selector("td:has-text('kasun@prime.lk')")
            page.screenshot(path=f"{shots}/07-users-dark.png")
            page.click(".nav a[data-route=notifications]")
            page.wait_for_selector(".page-head:has-text('Notifications')")
            page.click(".nav a[data-route=settings]")
            page.wait_for_selector("h3:has-text('Appearance')")
            page.click(".chip:has-text('Light')")
            page.screenshot(path=f"{shots}/08-settings.png")

            # profile picture: Kasun's (set earlier) shows in the chat list; I add mine in Settings
            assert page.locator(".nav .me .avatar.has-pic").count() == 0
            page.set_input_files("input[type=file][accept^='image/png']", files=[{"name": "me.png", "mimeType": "image/png", "buffer": make_png(300, 200, (138, 42, 43))}])
            page.wait_for_selector(".toast:has-text('Profile photo updated')")
            page.wait_for_selector(".nav .me .avatar.has-pic")
            page.wait_for_selector(".settings .avatar.xl.has-pic")
            page.click(".nav a[data-route=chats]")
            page.wait_for_selector(".list-item:has-text('Kasun Silva') .avatar.has-pic")
            page.click(".list-item:has-text('Kasun Silva')")
            page.wait_for_selector(".msg:not(.mine) .avatar.has-pic")
            page.screenshot(path=f"{shots}/08c-profile-pictures.png")
            page.click(".nav a[data-route=settings]")
            page.click("button:has-text('Remove photo')")
            page.wait_for_selector(".toast:has-text('Profile photo removed')")
            page.wait_for_selector(".nav .me .avatar:not(.has-pic)")
            print("  ok  profile pictures: add / remove mine, others' shown in chats")

            # sign in on a phone: QR dialog, phone redeems it, desktop confirms
            page.click("button:has-text('Show QR code')")
            page.wait_for_selector(".modal:has-text('Sign in on your phone')")
            assert page.locator(".modal input").count() == 0   # no server address to type any more
            page.wait_for_selector(".modal svg")   # the first code appears by itself; replace it with a fresh one
            page.wait_for_timeout(300)
            with page.expect_response(lambda r: r.url.endswith("/api/auth/qr")) as resp:
                page.click(".modal button:has-text('New code')")
            url = resp.value.json()["url"]
            page.wait_for_selector(".modal svg")
            page.wait_for_selector(".modal :text('works once')")
            page.screenshot(path=f"{shots}/08b-phone-qr.png")
            token = url.split("token=")[1]
            r = requests.post(API + "/auth/qr/redeem", json={"token": token}, timeout=10)
            assert r.status_code == 200 and r.json()["user"]["email"] == "mala@prime.lk", r.text
            page.wait_for_selector(".toast:has-text('Signed in on your phone')")
            assert page.locator(".modal").count() == 0
            print("  ok  QR sign-in: desktop shows code, phone redeems, desktop confirms")
            print("  ok  users, notifications, settings pages")

            # reports (manager): summary, people, tasks, export, print layout
            page.click(".nav a[data-route=reports]")
            page.wait_for_selector(".tiles .tile")
            page.fill(".report-filters label:has-text('Deadline from') input", "2020-01-01")
            page.fill(".report-filters label:has-text('Deadline to') input", "2099-12-31")
            page.click("button:has-text('Run report')")
            page.wait_for_selector(".report td:has-text('Inspector was only available today')")
            page.wait_for_selector(".report td:has-text('Kasun Silva')")
            page.screenshot(path=f"{shots}/09a-reports.png", full_page=True)
            with page.expect_download() as xl:
                page.click("button:has-text('Excel')")
            assert xl.value.suggested_filename.endswith(".xlsx"), xl.value.suggested_filename
            assert open(xl.value.path(), "rb").read(2) == b"PK"          # a real Excel (zip) file
            for extra in page.context.pages[1:]:
                extra.close()
            page.emulate_media(media="print")
            page.screenshot(path=f"{shots}/09b-reports-print.png", full_page=True)
            assert page.locator(".nav").is_hidden()
            page.emulate_media(media="screen")
            print("  ok  reports: run, export to Excel, print / PDF layout")

            # administrator: approve the sign-up and grant task permissions
            page.click(".nav a[data-route=settings]")
            page.click("button:has-text('Sign out')")
            page.wait_for_selector(".auth-card")
            page.fill("input[type=email]", "boss@prime.lk")
            page.fill("input[type=password]", "BossPass2026")
            page.click("button[type=submit]")
            page.wait_for_selector(".nav")
            page.click(".nav a[data-route=users]")
            page.wait_for_selector(".card:has-text('Waiting for approval') :text('Ruwan Signup')")
            page.screenshot(path=f"{shots}/09-users-approval.png")
            page.click(".card:has-text('Ruwan Signup') button:has-text('Approve')")
            page.wait_for_selector("tr:has-text('ruwan.s@prime.lk')")
            row = page.locator("tr:has-text('ruwan.s@prime.lk')")
            row.locator("td:nth-child(4) input[type=checkbox]").check()
            page.wait_for_selector(".toast:has-text('can now create tasks')")
            r = requests.post(API + "/auth/login", json={"email": "ruwan.s@prime.lk", "password": "RuwanPass2026"}, timeout=10).json()
            assert r["user"]["can_create_tasks"] and not r["user"]["can_delete_tasks"], r["user"]
            page.screenshot(path=f"{shots}/10-users-permissions.png")
            print("  ok  admin approves sign-up and grants 'create tasks'")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/debug/prime-server", sys.argv[2] if len(sys.argv) > 2 else "/tmp/pp24-shots")

# PrimeProjects24 — Desktop app (Tauri 2)

Windows and Ubuntu (22.04+) app. The Rust shell (`src-tauri/`) provides the system
tray, start-with-computer, single instance, native notifications, downloads to the
Downloads folder and the unread count. The screens (`ui/`) are plain HTML/CSS/JS —
no Node build step.

## Get the installers (easiest)

First move `deploy/github-workflow-desktop.yml` to `.github/workflows/desktop.yml`. Push the project to GitHub, open **Actions → Desktop app → Run workflow**. When it
finishes, download from the run's *Artifacts*:

- `PrimeProjects24-windows` → `…setup.exe` (installs for the current user) and `.msi`
- `PrimeProjects24-ubuntu` → `.deb` (`sudo apt install ./PrimeProjects24_…_amd64.deb`) and `.AppImage`

## Build on your own machine

Needs Rust and Node.js 18+.

- **Windows:** WebView2 is built into Windows 10/11. Install
  [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) ("Desktop development with C++").
- **Ubuntu:** `sudo apt install libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev build-essential`

```sh
cd desktop/src-tauri
npx @tauri-apps/cli@2 dev      # run with live reload of ui/
npx @tauri-apps/cli@2 build    # installers in target/release/bundle/
```

Windows installers must be built on Windows, Ubuntu packages on Linux (that's why
GitHub Actions is the simplest route).

## Using it

- First start: open **Server settings** on the sign-in screen and enter the server
  address (e.g. `https://projects.prime.lk`, or `http://localhost:8080` while testing).
- Closing the window keeps the app in the **system tray** so notifications keep
  arriving. Quit from the tray menu.
- **Settings → Start PrimeProjects24 when the computer starts** runs it hidden in the tray at login.
- Light/dark: moon button at the bottom of the sidebar, or Settings → Appearance.

## Try the UI in a browser

The UI also runs in a normal browser for quick checks (no tray/native notifications):
serve `desktop/ui/` with any static server, e.g. `python3 -m http.server -d desktop/ui 5500`.
`tests/ui_smoke.py` does this automatically and clicks through the main screens.

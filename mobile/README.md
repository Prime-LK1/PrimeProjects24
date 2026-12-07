# PrimeProjects24 — Mobile app (Flutter, Android & iOS)

Same features as the desktop app: tasks (create, assign, viewers, status with the
mandatory overdue reason, files, history, task chat), main/group/direct chats with
files and photos, seen ticks and "Message info", notifications, the Users page
(approvals, roles, task permissions, password resets), settings, light/dark theme,
self-registration, and **sign-in by scanning a QR code from the desktop app**.
The app stays signed in (the session renews itself whenever the app is used).

## Install on an Android phone (quickest)

1. Copy `PrimeProjects24-android.apk` (from the `dist` folder, or the file I sent) to the phone and open it.
   Android asks to allow installing from this source — allow it once.
2. Open PrimeProjects24 and sign in with email and password (or **Create an account**), or tap
   **Scan QR from desktop** and scan the code from the desktop app (*Settings → Sign in on your phone*).

The server address is built into the APK: `--dart-define=SERVER_URL=…` (the GitHub build uses the
`APP_SERVER_URL` secret; `build-mobile-apk.cmd` asks for it). Without it the app uses
`http://10.0.2.2:8080`, which is the PC's localhost from the Android emulator.

## Notifications

- **While the app is open:** works out of the box (live connection).
- **When the app is in the background or closed:** needs Firebase Cloud Messaging (free).
  One-time setup, about 10 minutes:
  1. Go to https://console.firebase.google.com → **Add project** (e.g. "PrimeProjects24"; Analytics not needed).
  2. **Add app → Android**, package name **`lk.pela.prime_mobile`** → download **`google-services.json`**
     and put it in `mobile/android/app/`. Rebuild the APK (`build-mobile-apk.cmd`) and reinstall it.
  3. In Firebase: **Project settings → Service accounts → Generate new private key**. Save the JSON file
     next to the server (never in git), e.g. `C:\prime\firebase-service-account.json`, and add to `.env`:
     `FCM_SERVICE_ACCOUNT_FILE=C:\prime\firebase-service-account.json`
  4. Restart the server. Its log says "mobile push notifications enabled".

  The server then pushes new messages (one notification per chat), assigned tasks, status changes,
  new sign-ups and file-expiry warnings to phones that don't have the app open. Muted chats stay quiet.
  Tapping a notification opens the chat or task.

## Build it yourself (Windows)

Needs [Flutter](https://docs.flutter.dev/get-started/install/windows/mobile) and Android Studio
(for the Android SDK). Then double-click **`build-mobile-apk.cmd`** in the project folder,
or run in `mobile\`:

```
flutter build apk --release                  # one APK for all phones
flutter build apk --release --split-per-abi  # smaller APKs per phone type (arm64 fits almost all phones)
```

To run on a phone connected by USB (with USB debugging on): `run-mobile.cmd` (= `flutter run`).

## Release signing key

Release APKs are signed with Prime's own key, `secrets/prime-release.jks` (not in git). The build finds it
through `mobile/android/key.properties` (also not in git); the passwords are in
`secrets/README-android-signing.txt`. Without `key.properties` the build falls back to the debug key.

**Keep the `secrets` folder backed up and private.** Every update must be signed with the same key, or
phones refuse to install it over the old version. The GitHub build uses the same key from repository
secrets (see [docs/DEPLOYMENT.md](../docs/DEPLOYMENT.md)).

Phones that installed an earlier test APK (signed with the debug key) must uninstall it once before
installing a release-signed APK.

## iPhone

The code supports iOS, but building it needs a Mac with Xcode and an Apple Developer account
($99/year). For iOS push also add `GoogleService-Info.plist` from Firebase and an APNs key in
Firebase → Project settings → Cloud Messaging.

## Tests

- `flutter test` — unit tests
- `python3 tests/mobile_ui_test.py target/debug/prime-server` (from the project root) — runs the whole
  app against a demo server in a phone-sized window and saves screenshots (Linux, needs Flutter).

// This build's version, set by the build: --dart-define=APP_BUILD=<n> --dart-define=APP_VERSION=1.0.<n>
// (the GitHub workflow uses its run number). Build 0 = development: never offers updates.
const int appBuild = int.fromEnvironment('APP_BUILD', defaultValue: 0);
const String appVersion = String.fromEnvironment('APP_VERSION', defaultValue: 'dev');

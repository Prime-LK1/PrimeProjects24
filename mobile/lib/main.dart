// PrimeProjects24 mobile app (Android / iOS).
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import 'api.dart';
import 'app_state.dart';
import 'screens/auth_screens.dart';
import 'screens/home_screen.dart';
import 'theme.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final state = AppState();
  runApp(ChangeNotifierProvider.value(value: state, child: const PrimeApp()));
  state.boot();
}

class PrimeApp extends StatelessWidget {
  const PrimeApp({super.key});
  @override
  Widget build(BuildContext context) {
    final mode = context.select<AppState, ThemeMode>((s) => s.themeMode);
    return MaterialApp(
      title: 'PrimeProjects24',
      debugShowCheckedModeBanner: false,
      theme: buildTheme(Brightness.light),
      darkTheme: buildTheme(Brightness.dark),
      themeMode: mode,
      home: const Gate(),
    );
  }
}

/// Splash → sign-in → first-login password change → app.
class Gate extends StatelessWidget {
  const Gate({super.key});
  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    if (s.booting) return const Splash();
    if (s.user == null && s.offline && api.signedIn) {
      return Splash(
        message: 'Cannot reach the server at ${api.server}.',
        action: FilledButton(onPressed: s.retryOffline, child: const Text('Try again')),
        secondary: TextButton(
          onPressed: () async {
            await api.clearTokens();
            s.retryOffline();
          },
          child: const Text('Sign in to a different server'),
        ),
      );
    }
    if (s.user == null) return const AuthScreen();
    if (s.user!.mustChangePassword) return const FirstPasswordScreen();
    return const HomeScreen();
  }
}

class Splash extends StatelessWidget {
  final String? message;
  final Widget? action, secondary;
  const Splash({super.key, this.message, this.action, this.secondary});
  @override
  Widget build(BuildContext context) => Scaffold(
    backgroundColor: Brand.nav,
    body: Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Container(
              decoration: BoxDecoration(border: Border.all(color: Colors.white, width: 2)),
              child: Image.asset('assets/logo.png', width: 180),
            ),
            const SizedBox(height: 24),
            if (message == null) const CircularProgressIndicator(color: Colors.white),
            if (message != null)
              Text(
                message!,
                textAlign: TextAlign.center,
                style: const TextStyle(color: Colors.white),
              ),
            if (action != null) ...[const SizedBox(height: 16), action!],
            ?secondary,
          ],
        ),
      ),
    ),
  );
}

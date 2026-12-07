// Sign-in, forgot password, self-registration and the first-login password change.
import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../api.dart';
import '../app_state.dart';
import '../theme.dart';
import 'qr_login_screen.dart';

enum _Mode { login, forgot, reset, register, verify, done }

class AuthScreen extends StatefulWidget {
  const AuthScreen({super.key});
  @override
  State<AuthScreen> createState() => _AuthScreenState();
}

class _AuthScreenState extends State<AuthScreen> {
  _Mode mode = _Mode.login;
  final email = TextEditingController(), password = TextEditingController(), server = TextEditingController();
  final name = TextEditingController(), code = TextEditingController(), pw1 = TextEditingController(), pw2 = TextEditingController();
  String? error, info;
  bool busy = false, showServer = false;
  Map<String, dynamic>? signup; // server's sign-up settings

  @override
  void initState() {
    super.initState();
    server.text = api.server;
    SharedPreferences.getInstance().then((p) => email.text = p.getString('pp24.lastEmail') ?? '');
    _loadSignup();
  }

  Future<void> _loadSignup() async {
    final cfg = await api.publicConfig(server.text);
    if (mounted) setState(() => signup = cfg);
  }

  void _go(_Mode m, {String? info}) => setState(() {
    mode = m;
    error = null;
    this.info = info;
    code.clear();
    pw1.clear();
    pw2.clear();
  });

  Future<void> _run(Future<void> Function() fn) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await fn();
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> _login() => _run(() async {
    if (email.text.trim().isEmpty || password.text.isEmpty) throw 'Enter your email and password.';
    await api.setServer(server.text.isEmpty ? api.server : server.text);
    (await SharedPreferences.getInstance()).setString('pp24.lastEmail', email.text.trim());
    final t = await api.req('POST', '/auth/login', body: {'email': email.text.trim(), 'password': password.text}, retry: false);
    final user = await api.saveTokens(Map<String, dynamic>.from(t));
    if (mounted) await context.read<AppState>().signedIn(user);
  });

  Future<void> _forgot() => _run(() async {
    if (email.text.trim().isEmpty) throw 'Enter your email.';
    await api.setServer(server.text);
    await api.post('/auth/forgot-password', {'email': email.text.trim()});
    _go(_Mode.reset, info: 'If ${email.text.trim()} has an account, we\'ve emailed a 6-digit code. It expires in 15 minutes.');
  });

  Future<void> _reset() => _run(() async {
    if (pw1.text != pw2.text) throw 'The new passwords don\'t match.';
    await api.post('/auth/reset-password', {'email': email.text.trim(), 'code': code.text.trim(), 'new_password': pw1.text});
    password.clear();
    _go(_Mode.login, info: 'Password updated — sign in with your new password.');
  });

  Future<void> _register() => _run(() async {
    if (name.text.trim().isEmpty || email.text.trim().isEmpty) throw 'Enter your name and email.';
    await api.setServer(server.text);
    final r = await api.post('/auth/register', {'email': email.text.trim(), 'full_name': name.text.trim()});
    _go(_Mode.verify, info: r['message']);
  });

  Future<void> _verify() => _run(() async {
    if (pw1.text != pw2.text) throw 'The passwords don\'t match.';
    final r = await api.post('/auth/register/verify', {'email': email.text.trim(), 'code': code.text.trim(), 'password': pw1.text});
    if (r['status'] == 'active' && r['tokens'] != null) {
      final user = await api.saveTokens(Map<String, dynamic>.from(r['tokens']));
      if (mounted) await context.read<AppState>().signedIn(user);
    } else {
      _go(_Mode.done, info: r['message']);
    }
  });

  Widget _field(
    String label,
    TextEditingController c, {
    bool obscure = false,
    TextInputType? type,
    String? hint,
    List<String>? autofill,
    int? maxLength,
  }) => Padding(
    padding: const EdgeInsets.only(bottom: 12),
    child: TextField(
      controller: c,
      obscureText: obscure,
      keyboardType: type,
      maxLength: maxLength,
      autofillHints: autofill,
      decoration: InputDecoration(labelText: label, hintText: hint, counterText: ''),
    ),
  );

  Widget _button(String label, VoidCallback onTap) => SizedBox(
    width: double.infinity,
    child: FilledButton(onPressed: busy ? null : onTap, child: Text(busy ? 'Please wait…' : label)),
  );

  Widget _link(String label, VoidCallback onTap) => TextButton(onPressed: onTap, child: Text(label));

  @override
  Widget build(BuildContext context) {
    final domains = (signup?['allowed_email_domains'] as List?)?.cast<String>() ?? [];
    final signupOn = signup != null && signup!['signup_mode'] != 'off';
    final serverBox = Column(
      children: [if (showServer) _field('Server address', server, type: TextInputType.url, hint: 'https://projects.prime.lk')],
    );
    final List<Widget> body = switch (mode) {
      _Mode.login => [
        const _Title('Sign in to PrimeProjects24'),
        _field('Email', email, type: TextInputType.emailAddress, autofill: [AutofillHints.email]),
        _field('Password', password, obscure: true, autofill: [AutofillHints.password]),
        serverBox,
        _button('Sign in', _login),
        if (Platform.isAndroid || Platform.isIOS) ...[
          const SizedBox(height: 10),
          SizedBox(
            width: double.infinity,
            child: OutlinedButton.icon(
              icon: const Icon(Icons.qr_code_scanner),
              label: const Text('Scan QR from desktop'),
              onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const QrLoginScreen())),
            ),
          ),
        ],
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            _link('Forgot password?', () => _go(_Mode.forgot)),
            _link(showServer ? 'Hide server' : 'Server settings', () => setState(() => showServer = !showServer)),
          ],
        ),
        if (signupOn)
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [const Text('New here?'), _link('Create an account', () => _go(_Mode.register))],
          )
        else
          const _Hint('New here? Your administrator creates your account and emails you a one-time password.'),
      ],
      _Mode.forgot => [
        const _Title('Reset your password'),
        _field('Email', email, type: TextInputType.emailAddress),
        serverBox,
        _button('Email me a code', _forgot),
        _link('Back to sign in', () => _go(_Mode.login)),
      ],
      _Mode.reset => [
        _field('Code from the email', code, type: TextInputType.number, maxLength: 6, autofill: [AutofillHints.oneTimeCode]),
        _field('New password', pw1, obscure: true),
        _field('Repeat new password', pw2, obscure: true),
        const _Hint('At least 8 characters, with a letter and a number.'),
        _button('Set new password', _reset),
        _link('Back to sign in', () => _go(_Mode.login)),
      ],
      _Mode.register => [
        const _Title('Create your PrimeProjects24 account'),
        _field('Full name', name, autofill: [AutofillHints.name]),
        _field('Work email', email, type: TextInputType.emailAddress, hint: domains.isEmpty ? 'you@company.com' : 'name@${domains.first}'),
        if (domains.isNotEmpty) _Hint('Use your company email (${domains.map((d) => '@$d').join(', ')}).'),
        if (signup?['signup_mode'] == 'approval') const _Hint('An administrator approves new accounts before you can sign in.'),
        _button('Email me a code', _register),
        _link('I already have an account', () => _go(_Mode.login)),
      ],
      _Mode.verify => [
        _field('Code from the email', code, type: TextInputType.number, maxLength: 6, autofill: [AutofillHints.oneTimeCode]),
        _field('Choose a password', pw1, obscure: true, autofill: [AutofillHints.newPassword]),
        _field('Repeat password', pw2, obscure: true),
        const _Hint('At least 8 characters, with a letter and a number.'),
        _button('Create account', _verify),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [_link('Use a different email', () => _go(_Mode.register)), _link('Back to sign in', () => _go(_Mode.login))],
        ),
      ],
      _Mode.done => [const _Title('Almost there!'), _button('Back to sign in', () => _go(_Mode.login))],
    };
    return Scaffold(
      body: Container(
        decoration: BoxDecoration(
          gradient: Theme.of(context).brightness == Brightness.dark
              ? const RadialGradient(colors: [Color(0xFF2A1212), Color(0xFF0C0909)], center: Alignment(-0.4, -0.6), radius: 1.2)
              : const LinearGradient(colors: [Brand.maroon, Brand.maroonDark], begin: Alignment.topLeft, end: Alignment.bottomRight),
        ),
        child: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(20),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 420),
                child: Card(
                  child: Padding(
                    padding: const EdgeInsets.all(22),
                    child: AutofillGroup(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Center(child: Image.asset('assets/logo.png', width: 160)),
                          const SizedBox(height: 14),
                          if (info != null)
                            Padding(
                              padding: const EdgeInsets.only(bottom: 12),
                              child: Text(info!, textAlign: TextAlign.center),
                            ),
                          ...body,
                          if (error != null)
                            Padding(
                              padding: const EdgeInsets.only(top: 8),
                              child: Text(error!, style: const TextStyle(color: Brand.overdue)),
                            ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _Title extends StatelessWidget {
  final String text;
  const _Title(this.text);
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 14),
    child: Text(text, textAlign: TextAlign.center, style: Theme.of(context).textTheme.titleMedium),
  );
}

class _Hint extends StatelessWidget {
  final String text;
  const _Hint(this.text);
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 12),
    child: Text(text, textAlign: TextAlign.center, style: Theme.of(context).textTheme.bodySmall),
  );
}

/// Shown after the first sign-in with the emailed one-time password.
class FirstPasswordScreen extends StatelessWidget {
  const FirstPasswordScreen({super.key});
  @override
  Widget build(BuildContext context) {
    final s = context.watch<AppState>();
    return Scaffold(
      appBar: AppBar(
        title: const Text('Choose your password'),
        actions: [
          TextButton(
            onPressed: s.signOut,
            child: const Text('Sign out', style: TextStyle(color: Colors.white)),
          ),
        ],
      ),
      body: SingleChildScrollView(
        padding: const EdgeInsets.all(20),
        child: ChangePasswordForm(
          intro: 'Welcome, ${s.user?.fullName ?? ''}! Choose your own password to continue.',
          currentLabel: 'One-time password (from the email)',
          onDone: (u) => s.signedIn(u),
        ),
      ),
    );
  }
}

class ChangePasswordForm extends StatefulWidget {
  final String? intro;
  final String currentLabel;
  final void Function(dynamic user) onDone;
  const ChangePasswordForm({super.key, this.intro, this.currentLabel = 'Current password', required this.onDone});
  @override
  State<ChangePasswordForm> createState() => _ChangePasswordFormState();
}

class _ChangePasswordFormState extends State<ChangePasswordForm> {
  final cur = TextEditingController(), pw1 = TextEditingController(), pw2 = TextEditingController();
  String? error;
  bool busy = false;

  Future<void> _save() async {
    setState(() {
      error = null;
      busy = true;
    });
    try {
      if (pw1.text != pw2.text) throw 'The new passwords don\'t match.';
      final t = await api.post('/auth/change-password', {'current_password': cur.text, 'new_password': pw1.text});
      final u = await api.saveTokens(Map<String, dynamic>.from(t));
      cur.clear();
      pw1.clear();
      pw2.clear();
      widget.onDone(u);
    } catch (e) {
      setState(() => error = e.toString());
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (widget.intro != null) Padding(padding: const EdgeInsets.only(bottom: 16), child: Text(widget.intro!)),
      TextField(
        controller: cur,
        obscureText: true,
        decoration: InputDecoration(labelText: widget.currentLabel),
      ),
      const SizedBox(height: 12),
      TextField(
        controller: pw1,
        obscureText: true,
        decoration: const InputDecoration(labelText: 'New password'),
      ),
      const SizedBox(height: 12),
      TextField(
        controller: pw2,
        obscureText: true,
        decoration: const InputDecoration(labelText: 'Repeat new password'),
      ),
      const SizedBox(height: 8),
      Text('At least 8 characters, with a letter and a number.', style: Theme.of(context).textTheme.bodySmall),
      if (error != null)
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: Text(error!, style: const TextStyle(color: Brand.overdue)),
        ),
      const SizedBox(height: 14),
      FilledButton(onPressed: busy ? null : _save, child: Text(busy ? 'Please wait…' : 'Save password')),
    ],
  );
}

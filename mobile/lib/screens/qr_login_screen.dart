// Sign in by scanning the QR code shown in the desktop app
// (desktop: Settings → "Sign in on your phone").
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:provider/provider.dart';

import '../api.dart';
import '../app_state.dart';

/// Parses "primeprojects24://login?server=…&token=…". Returns null if it isn't one.
({String server, String token})? parseLoginQr(String raw) {
  final uri = Uri.tryParse(raw.trim());
  if (uri == null || uri.scheme != 'primeprojects24' || uri.host != 'login') return null;
  final server = uri.queryParameters['server'], token = uri.queryParameters['token'];
  if (server == null || token == null || server.isEmpty || token.isEmpty) return null;
  return (server: server, token: token);
}

class QrLoginScreen extends StatefulWidget {
  const QrLoginScreen({super.key});
  @override
  State<QrLoginScreen> createState() => _QrLoginScreenState();
}

class _QrLoginScreenState extends State<QrLoginScreen> {
  final controller = MobileScannerController(formats: const [BarcodeFormat.qrCode]);
  bool busy = false;
  String? error;

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  Future<void> _onDetect(BarcodeCapture capture) async {
    if (busy) return;
    for (final b in capture.barcodes) {
      final qr = parseLoginQr(b.rawValue ?? '');
      if (qr == null) {
        setState(() => error = 'That QR code isn\'t a PrimeProjects24 sign-in code.');
        continue;
      }
      setState(() {
        busy = true;
        error = null;
      });
      try {
        // The server address is built into the app; the one in the code is ignored.
        final t = await api.req('POST', '/auth/qr/redeem', body: {'token': qr.token}, retry: false);
        final user = await api.saveTokens(Map<String, dynamic>.from(t));
        if (!mounted) return;
        await context.read<AppState>().signedIn(user);
        if (mounted) Navigator.pop(context);
      } catch (e) {
        if (mounted) {
          setState(() {
            busy = false;
            error = e.toString();
          });
        }
      }
      return;
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Scan QR from desktop')),
    body: Column(
      children: [
        Expanded(
          child: Stack(
            fit: StackFit.expand,
            children: [
              MobileScanner(
                controller: controller,
                onDetect: _onDetect,
                errorBuilder: (c, e) => Center(
                  child: Padding(
                    padding: const EdgeInsets.all(24),
                    child: Text('Camera not available: ${e.errorDetails?.message ?? e.errorCode.name}', textAlign: TextAlign.center),
                  ),
                ),
              ),
              Center(
                child: Container(
                  width: 240,
                  height: 240,
                  decoration: BoxDecoration(
                    border: Border.all(color: Colors.white, width: 3),
                    borderRadius: BorderRadius.circular(16),
                  ),
                ),
              ),
              if (busy)
                const ColoredBox(
                  color: Colors.black45,
                  child: Center(child: CircularProgressIndicator(color: Colors.white)),
                ),
            ],
          ),
        ),
        Container(
          width: double.infinity,
          padding: const EdgeInsets.all(18),
          color: Theme.of(context).colorScheme.surface,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Text(
                'On your computer, open PrimeProjects24 → Settings → "Sign in on your phone", then point the camera at the QR code.',
                textAlign: TextAlign.center,
              ),
              if (error != null) ...[
                const SizedBox(height: 10),
                Text(
                  error!,
                  textAlign: TextAlign.center,
                  style: const TextStyle(color: Color(0xFFB33A3A)),
                ),
              ],
            ],
          ),
        ),
      ],
    ),
  );
}

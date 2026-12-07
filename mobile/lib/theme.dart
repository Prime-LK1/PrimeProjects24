// PELa matte maroon theme, light and dark (same palette as the desktop app).
import 'package:material_ui/material_ui.dart';

class Brand {
  static const maroon = Color(0xFF8A2A2B);
  static const maroonDark = Color(0xFF6F2021);
  static const nav = Color(0xFF6B2425);
  static const accent = Color(0xFFB23A3A);
  static const pending = Color(0xFF7A7070);
  static const ongoing = Color(0xFF3A6EA5);
  static const overdue = Color(0xFFB33A3A);
  static const completed = Color(0xFF3D8358);
  static const seenBlue = Color(0xFFB4E1FF);

  static Color status(String s) => switch (s) {
    'ongoing' => ongoing,
    'overdue' => overdue,
    'completed' => completed,
    _ => pending,
  };
  static Color priority(String p) => switch (p) {
    'urgent' => overdue,
    'high' => const Color(0xFFC98A3A),
    'normal' => ongoing,
    _ => const Color(0xFFB9B0B0),
  };
}

ThemeData buildTheme(Brightness b) {
  final dark = b == Brightness.dark;
  final scheme = ColorScheme.fromSeed(
    seedColor: Brand.maroon,
    brightness: b,
    primary: dark ? const Color(0xFFB04848) : Brand.maroon,
    onPrimary: Colors.white,
    surface: dark ? const Color(0xFF161111) : Colors.white,
    error: Brand.overdue,
  );
  final bg = dark ? const Color(0xFF0C0909) : const Color(0xFFF5F2F2);
  final border = dark ? const Color(0xFF342626) : const Color(0xFFE6DDDD);
  return ThemeData(
    useMaterial3: true,
    colorScheme: scheme,
    scaffoldBackgroundColor: bg,
    dividerColor: border,
    appBarTheme: AppBarTheme(
      backgroundColor: dark ? const Color(0xFF120C0C) : Brand.nav,
      foregroundColor: Colors.white,
      elevation: 0,
      centerTitle: false,
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: dark ? const Color(0xFF161111) : Colors.white,
      indicatorColor: Brand.maroon.withValues(alpha: dark ? 0.45 : 0.15),
      iconTheme: WidgetStateProperty.resolveWith(
        (s) => IconThemeData(color: s.contains(WidgetState.selected) ? (dark ? Colors.white : Brand.maroon) : null),
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: dark ? const Color(0xFF1C1515) : Colors.white,
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(8),
        borderSide: BorderSide(color: border),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(8),
        borderSide: BorderSide(color: border),
      ),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: dark ? const Color(0xFF8F3232) : Brand.maroon,
        foregroundColor: Colors.white,
        minimumSize: const Size(0, 44),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        minimumSize: const Size(0, 44),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      ),
    ),
    cardTheme: CardThemeData(
      color: scheme.surface,
      elevation: 0,
      margin: EdgeInsets.zero,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(10),
        side: BorderSide(color: border),
      ),
    ),
    chipTheme: ChipThemeData(
      selectedColor: Brand.maroon,
      checkmarkColor: Colors.white,
      secondaryLabelStyle: const TextStyle(color: Colors.white),
    ),
    floatingActionButtonTheme: const FloatingActionButtonThemeData(backgroundColor: Brand.maroon, foregroundColor: Colors.white),
  );
}

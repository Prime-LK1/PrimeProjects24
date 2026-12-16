// Server API client: address, tokens (auto refresh), uploads and downloads.
import 'dart:io';

import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'models.dart';

class ApiException implements Exception {
  final int status;
  final String message;
  ApiException(this.status, this.message);
  @override
  String toString() => message;
}

class Api {
  Api._();
  static final Api instance = Api._();

  static const _kAuth = 'pp24.auth';

  /// Server address, fixed at build time: `--dart-define=SERVER_URL=https://…` (GitHub secret
  /// APP_SERVER_URL). The default reaches the PC's localhost from the Android emulator.
  static final String serverUrl = const String.fromEnvironment(
    'SERVER_URL',
    defaultValue: 'http://10.0.2.2:8080',
  ).trim().replaceAll(RegExp(r'/+$'), '');
  final String server = serverUrl;
  String? access, refresh;
  int expiresAt = 0;
  VoidCallback? onSignedOut;

  final Dio _dio = Dio(
    BaseOptions(
      connectTimeout: const Duration(seconds: 15),
      receiveTimeout: const Duration(minutes: 5),
      sendTimeout: const Duration(minutes: 10),
      validateStatus: (_) => true,
    ),
  );

  bool get _mobile => !kIsWeb && (Platform.isAndroid || Platform.isIOS);
  final _secure = const FlutterSecureStorage();

  Future<void> load() async {
    final p = await SharedPreferences.getInstance();
    p.remove('pp24.server'); // the address used to be typed in by users; now it's built in
    final raw = _mobile ? await _secure.read(key: _kAuth) : p.getString(_kAuth);
    if (raw != null) {
      final parts = raw.split('\n');
      if (parts.length == 3) {
        access = parts[0];
        refresh = parts[1];
        expiresAt = int.tryParse(parts[2]) ?? 0;
      }
    }
  }

  bool get signedIn => refresh != null;

  /// Stores tokens from a TokenResponse; returns its user.
  Future<User> saveTokens(Json t) async {
    access = t['access_token'];
    refresh = t['refresh_token'];
    expiresAt = DateTime.now().millisecondsSinceEpoch + ((t['expires_in'] as num).toInt() * 1000);
    final raw = '$access\n$refresh\n$expiresAt';
    if (_mobile) {
      await _secure.write(key: _kAuth, value: raw);
    } else {
      (await SharedPreferences.getInstance()).setString(_kAuth, raw);
    }
    return User.fromJson(t['user']);
  }

  Future<void> clearTokens() async {
    access = refresh = null;
    expiresAt = 0;
    if (_mobile) {
      await _secure.delete(key: _kAuth);
    } else {
      (await SharedPreferences.getInstance()).remove(_kAuth);
    }
  }

  Future<void>? _refreshing;
  Future<void> refreshTokens() {
    return _refreshing ??= () async {
      try {
        if (refresh == null) throw ApiException(401, 'Not signed in');
        final r = await _dio.post('$server/api/auth/refresh', data: {'refresh_token': refresh});
        if (r.statusCode != 200) {
          if (r.statusCode == 401) {
            await clearTokens();
            onSignedOut?.call();
          }
          throw ApiException(r.statusCode ?? 0, 'Your session has ended. Please sign in again.');
        }
        await saveTokens(Map<String, dynamic>.from(r.data));
      } finally {
        _refreshing = null;
      }
    }();
  }

  /// A valid access token (refreshed shortly before it expires).
  Future<String?> freshToken() async {
    if (refresh != null && expiresAt - DateTime.now().millisecondsSinceEpoch < 60000) {
      await refreshTokens();
    }
    return access;
  }

  Map<String, String> get authHeader => access == null ? {} : {'Authorization': 'Bearer $access'};

  Future<dynamic> req(String method, String path, {Object? body, bool retry = true}) async {
    try {
      await freshToken();
    } catch (_) {}
    Response r;
    try {
      r = await _dio.request(
        '$server/api$path',
        data: body,
        options: Options(method: method, headers: authHeader, contentType: 'application/json'),
      );
    } on DioException {
      throw ApiException(0, 'Cannot reach the server. Check your internet connection.');
    }
    if (r.statusCode == 401 && retry && refresh != null) {
      await refreshTokens();
      return req(method, path, body: body, retry: false);
    }
    final data = r.data;
    if ((r.statusCode ?? 500) >= 400) {
      final msg = data is Map ? (data['message'] ?? 'Request failed') : 'Request failed (${r.statusCode})';
      throw ApiException(r.statusCode ?? 0, msg.toString());
    }
    return data;
  }

  Future<dynamic> get(String p) => req('GET', p);
  Future<dynamic> post(String p, [Object? b]) => req('POST', p, body: b ?? {});
  Future<dynamic> patch(String p, Object b) => req('PATCH', p, body: b);
  Future<dynamic> put(String p, Object b) => req('PUT', p, body: b);
  Future<dynamic> del(String p) => req('DELETE', p);

  /// Sign-up settings (no sign-in needed). Null when the server can't be reached.
  Future<Json?> publicConfig([String? at]) async {
    try {
      final r = await _dio.get('${(at ?? server).replaceAll(RegExp(r'/+$'), '')}/api/public-config');
      return r.statusCode == 200 ? Map<String, dynamic>.from(r.data) : null;
    } catch (_) {
      return null;
    }
  }

  static const maxFileBytes = 100 * 1024 * 1024;

  /// Uploads one file (streamed); onProgress gets 0..1. Returns the attachment.
  Future<Attachment> upload(String name, int length, Stream<List<int>> Function() open, {void Function(double)? onProgress}) async {
    if (length > maxFileBytes) throw ApiException(413, '"$name" is larger than 100 MB');
    if (length == 0) throw ApiException(400, '"$name" is empty');
    await freshToken();
    final form = FormData.fromMap({'file': MultipartFile.fromStream(open, length, filename: name)});
    Response r;
    try {
      r = await _dio.post(
        '$server/api/files',
        data: form,
        options: Options(headers: authHeader),
        onSendProgress: (sent, total) => onProgress?.call(total > 0 ? sent / total : 0),
      );
    } on DioException {
      throw ApiException(0, 'Upload failed: cannot reach the server');
    }
    if (r.statusCode != 200) {
      throw ApiException(r.statusCode ?? 0, r.data is Map ? r.data['message'] ?? 'Upload failed' : 'Upload failed');
    }
    return Attachment.fromJson(Map<String, dynamic>.from(r.data));
  }

  String fileUrl(String id) => '$server/api/files/$id';

  // ---------- profile pictures ----------
  final _avatars = <String, Future<Uint8List?>>{};

  /// A user's picture (cached per version for this session); null if none or unreachable.
  Future<Uint8List?> avatarBytes(String userId, int version) {
    final key = '$userId:$version';
    return _avatars.putIfAbsent(key, () async {
      try {
        await freshToken();
        final r = await _dio.get<List<int>>(
          '$server/api/users/$userId/avatar?v=$version',
          options: Options(headers: authHeader, responseType: ResponseType.bytes),
        );
        if (r.statusCode == 200 && r.data != null) return Uint8List.fromList(r.data!);
      } catch (_) {}
      _avatars.remove(key); // try again next time
      return null;
    });
  }

  /// Sets my profile picture (any image; the server crops the centre square). Returns my profile.
  Future<Map<String, dynamic>> setAvatar(String name, List<int> bytes) async {
    if (bytes.length > 15 * 1024 * 1024) throw ApiException(413, 'Pictures must be smaller than 15 MB');
    await freshToken();
    Response r;
    try {
      r = await _dio.put(
        '$server/api/me/avatar',
        data: FormData.fromMap({'file': MultipartFile.fromBytes(bytes, filename: name)}),
        options: Options(headers: authHeader),
      );
    } on DioException {
      throw ApiException(0, 'Cannot reach the server');
    }
    if (r.statusCode != 200) throw ApiException(r.statusCode ?? 0, r.data is Map ? r.data['message'] ?? 'Upload failed' : 'Upload failed');
    return Map<String, dynamic>.from(r.data);
  }

  /// Downloads a file into the app's Downloads folder; returns the saved path.
  Future<String> download(Attachment a, {void Function(int received, int total)? onBytes, CancelToken? cancelToken}) async {
    if (a.expired) throw ApiException(410, '"${a.fileName}" has expired and was deleted from the server');
    return downloadPath('/files/${a.id}?download=1', a.fileName, onBytes: onBytes, cancelToken: cancelToken);
  }

  /// Downloads any server file (e.g. a report export) into the app's Downloads folder.
  Future<String> downloadPath(
    String apiPath,
    String fileName, {
    void Function(int received, int total)? onBytes,
    CancelToken? cancelToken,
  }) async {
    await freshToken();
    final base = Platform.isAndroid
        ? (await getExternalStorageDirectory() ?? await getApplicationDocumentsDirectory())
        : (await getDownloadsDirectory() ?? await getApplicationDocumentsDirectory());
    final dir = Directory('${base.path}${Platform.pathSeparator}PrimeProjects24');
    await dir.create(recursive: true);
    final safe = fileName.replaceAll(RegExp(r'[<>:"/\\|?*\x00-\x1f]'), '_');
    var path = '${dir.path}${Platform.pathSeparator}$safe';
    final dot = safe.lastIndexOf('.');
    for (var n = 2; await File(path).exists(); n++) {
      final stem = dot > 0 ? safe.substring(0, dot) : safe;
      final ext = dot > 0 ? safe.substring(dot) : '';
      path = '${dir.path}${Platform.pathSeparator}$stem ($n)$ext';
    }
    final r = await _dio.download(
      '$server/api$apiPath',
      path,
      options: Options(headers: authHeader),
      cancelToken: cancelToken,
      deleteOnError: true,
      onReceiveProgress: (got, total) => onBytes?.call(got, total),
    );
    if (r.statusCode != 200) {
      try {
        await File(path).delete();
      } catch (_) {}
      throw ApiException(r.statusCode ?? 0, 'Download failed (${r.statusCode})');
    }
    return path;
  }
}

final api = Api.instance;

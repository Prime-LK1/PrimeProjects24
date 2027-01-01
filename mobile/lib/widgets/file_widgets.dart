// Picking, uploading, previewing, downloading and opening files.
import 'dart:io';

import 'package:dio/dio.dart' show CancelToken, DioException;
import 'package:file_picker/file_picker.dart';
import 'package:image_picker/image_picker.dart';
import 'package:material_ui/material_ui.dart';
import 'package:open_filex/open_filex.dart';
import 'package:share_plus/share_plus.dart';

import '../api.dart';
import '../models.dart';
import '../theme.dart';
import '../util.dart';

/// A file chosen on the phone, ready to upload.
class LocalFile {
  final String name;
  final int length;
  final Stream<List<int>> Function() open;
  LocalFile(this.name, this.length, this.open);
}

/// Tests set this to stand in for the phone's own file picker.
@visibleForTesting
Future<List<LocalFile>> Function()? chooseFilesForTest;

/// Asks: Files / Photo from gallery / Take a photo. Returns the chosen files.
Future<List<LocalFile>> chooseFiles(BuildContext context) async {
  if (chooseFilesForTest != null) return chooseFilesForTest!();
  final mobile = Platform.isAndroid || Platform.isIOS;
  final choice = await showModalBottomSheet<String>(
    context: context,
    builder: (c) => SafeArea(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ListTile(
            leading: const Icon(Icons.attach_file),
            title: const Text('Files'),
            subtitle: const Text('Any type, up to 100 MB each'),
            onTap: () => Navigator.pop(c, 'files'),
          ),
          if (mobile)
            ListTile(
              leading: const Icon(Icons.photo_library_outlined),
              title: const Text('Photo from gallery'),
              onTap: () => Navigator.pop(c, 'gallery'),
            ),
          if (mobile)
            ListTile(
              leading: const Icon(Icons.photo_camera_outlined),
              title: const Text('Take a photo'),
              onTap: () => Navigator.pop(c, 'camera'),
            ),
        ],
      ),
    ),
  );
  if (choice == null) return [];
  if (choice == 'files') {
    final picked = await FilePicker.pickFiles();
    final out = <LocalFile>[];
    for (final f in picked) {
      final len = await f.length() ?? 0;
      out.add(LocalFile(f.name, len, () => f.readAsByteStream()));
    }
    return out;
  }
  final x = await ImagePicker().pickImage(source: choice == 'camera' ? ImageSource.camera : ImageSource.gallery, imageQuality: 85);
  if (x == null) return [];
  final len = await x.length();
  return [LocalFile(x.name, len, () => x.openRead())];
}

/// A download in progress (shown as a bar on the file and image cards).
class DownloadState {
  final int received, total;
  final CancelToken cancel;
  const DownloadState(this.received, this.total, this.cancel);
  double? get fraction => total > 0 ? (received / total).clamp(0.0, 1.0) : null;
  String get label =>
      total > 0 ? '${fmtSize(received)} of ${fmtSize(total)} · ${(fraction! * 100).floor()}%' : '${fmtSize(received)} downloaded';
}

/// Running downloads by attachment id. File cards listen to this to draw their progress bar.
final activeDownloads = ValueNotifier<Map<String, DownloadState>>({});

void _setDownload(String id, DownloadState? s) {
  final m = Map.of(activeDownloads.value);
  s == null ? m.remove(id) : m[id] = s;
  activeDownloads.value = m;
}

/// Downloads (if needed) and opens a file with the phone's default app.
Future<void> openAttachment(BuildContext context, Attachment a, {bool share = false}) async {
  if (a.expired) return toast(context, '"${a.fileName}" has expired and was deleted from the server', error: true);
  if (activeDownloads.value.containsKey(a.id)) return toast(context, '"${a.fileName}" is already downloading');
  final cancel = CancelToken();
  var cancelled = false;
  var last = DateTime.fromMillisecondsSinceEpoch(0);
  _setDownload(a.id, DownloadState(0, a.sizeBytes, cancel));
  final String? path;
  try {
    path = await guard<String?>(context, () async {
      try {
        return await api.download(
          a,
          cancelToken: cancel,
          onBytes: (got, total) {
            final now = DateTime.now();
            if (now.difference(last).inMilliseconds < 100 && got < total) return; // ~10 updates a second
            last = now;
            _setDownload(a.id, DownloadState(got, total > 0 ? total : a.sizeBytes, cancel));
          },
        );
      } on DioException catch (e) {
        if (CancelToken.isCancel(e)) {
          cancelled = true;
          return null;
        }
        rethrow;
      }
    });
  } finally {
    _setDownload(a.id, null);
  }
  if (cancelled && context.mounted) toast(context, 'Download of "${a.fileName}" cancelled');
  if (path == null || !context.mounted) return;
  if (share) {
    await SharePlus.instance.share(ShareParams(files: [XFile(path)]));
  } else {
    final r = await OpenFilex.open(path);
    if (r.type != ResultType.done && context.mounted) toast(context, 'Saved to $path (no app to open it)');
  }
}

String _ext(String name) {
  final i = name.lastIndexOf('.');
  return (i > 0 && i < name.length - 1 ? name.substring(i + 1) : 'file').toUpperCase();
}

/// Image preview loaded with the sign-in token.
class AuthImage extends StatelessWidget {
  final Attachment a;
  final double maxWidth, maxHeight;
  const AuthImage(this.a, {super.key, this.maxWidth = 240, this.maxHeight = 220});
  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: maxWidth, maxHeight: maxHeight),
      child: Image.network(
        api.fileUrl(a.id),
        headers: api.authHeader,
        fit: BoxFit.cover,
        errorBuilder: (_, _, _) => FileTile(a),
        loadingBuilder: (c, child, p) =>
            p == null ? child : const SizedBox(width: 120, height: 90, child: Center(child: CircularProgressIndicator(strokeWidth: 2))),
      ),
    ),
  );
}

class FileTile extends StatelessWidget {
  final Attachment a;
  final bool onBrand; // inside my maroon chat bubble
  final VoidCallback? onRemove;
  final bool showUploader;
  const FileTile(this.a, {super.key, this.onBrand = false, this.onRemove, this.showUploader = false});

  @override
  Widget build(BuildContext context) {
    final fg = onBrand ? Colors.white : null;
    final sub = [fmtSize(a.sizeBytes), if (showUploader) a.uploader.fullName].join(' · ');
    return InkWell(
      onTap: a.expired ? null : () => openAttachment(context, a),
      borderRadius: BorderRadius.circular(8),
      child: Container(
        padding: const EdgeInsets.all(8),
        decoration: BoxDecoration(
          color: onBrand ? Colors.white.withValues(alpha: 0.12) : Theme.of(context).colorScheme.surface,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: onBrand ? Colors.white24 : Theme.of(context).dividerColor),
        ),
        child: Opacity(
          opacity: a.expired ? 0.6 : 1,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 36,
                height: 36,
                alignment: Alignment.center,
                decoration: BoxDecoration(color: onBrand ? Colors.white24 : surface3(context), borderRadius: BorderRadius.circular(6)),
                child: Text(
                  _ext(a.fileName).length > 4 ? _ext(a.fileName).substring(0, 4) : _ext(a.fileName),
                  style: TextStyle(fontSize: 10, fontWeight: FontWeight.w700, color: onBrand ? Colors.white : Brand.maroon),
                ),
              ),
              const SizedBox(width: 10),
              Flexible(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      a.fileName,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: fg),
                    ),
                    Text(sub, style: TextStyle(fontSize: 12, color: onBrand ? Colors.white70 : muted(context))),
                    DownloadBar(a.id, onBrand: onBrand),
                    if (a.expired)
                      const Text('Expired — deleted from server', style: TextStyle(fontSize: 11.5, color: Color(0xFFB8803A)))
                    else if (a.expiresAt != null)
                      Text('Auto-deletes ${fmtRelative(a.expiresAt!)}', style: const TextStyle(fontSize: 11.5, color: Color(0xFFB8803A))),
                  ],
                ),
              ),
              if (!a.expired)
                ValueListenableBuilder(
                  valueListenable: activeDownloads,
                  builder: (context, running, menu) => running[a.id] == null
                      ? menu!
                      : IconButton(
                          key: Key('cancel-download-${a.id}'),
                          tooltip: 'Cancel download',
                          icon: Icon(Icons.close, size: 20, color: fg),
                          onPressed: () => running[a.id]!.cancel.cancel(),
                        ),
                  child: PopupMenuButton<String>(
                    icon: Icon(Icons.more_vert, size: 20, color: fg),
                    onSelected: (v) => v == 'remove' ? onRemove?.call() : openAttachment(context, a, share: v == 'share'),
                    itemBuilder: (_) => [
                      const PopupMenuItem(value: 'open', child: Text('Open')),
                      const PopupMenuItem(value: 'share', child: Text('Share / save…')),
                      if (onRemove != null) const PopupMenuItem(value: 'remove', child: Text('Remove')),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Progress bar + "1.2 MB of 6 MB · 20%" while this attachment downloads; nothing otherwise.
class DownloadBar extends StatelessWidget {
  final String id;
  final bool onBrand;
  const DownloadBar(this.id, {super.key, this.onBrand = false});
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: activeDownloads,
    builder: (context, running, _) {
      final d = running[id];
      if (d == null) return const SizedBox.shrink();
      return Padding(
        key: Key('download-$id'),
        padding: const EdgeInsets.only(top: 5),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            SizedBox(
              width: 170,
              child: LinearProgressIndicator(
                value: d.fraction,
                minHeight: 4,
                borderRadius: BorderRadius.circular(2),
                color: onBrand ? Colors.white : null,
                backgroundColor: onBrand ? Colors.white24 : null,
              ),
            ),
            const SizedBox(height: 3),
            Text(d.label, style: TextStyle(fontSize: 11, color: onBrand ? Colors.white70 : muted(context))),
          ],
        ),
      );
    },
  );
}

/// One upload in progress (shown in the chat composer / task files).
class UploadItem {
  final LocalFile file;
  double progress = 0;
  Attachment? done;
  bool failed = false;
  UploadItem(this.file);
}

class UploadChip extends StatelessWidget {
  final UploadItem u;
  final VoidCallback onRemove;
  const UploadChip(this.u, {super.key, required this.onRemove});
  @override
  Widget build(BuildContext context) {
    final ok = u.done != null;
    final (status, color) = u.failed
        ? ('Failed', Brand.overdue)
        : ok
        ? ('✓ Uploaded', Brand.completed)
        : u.progress >= 1
        ? ('Finishing…', muted(context))
        : ('Uploading ${(u.progress * 100).round()}%', muted(context));
    return Container(
      width: 170,
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        border: Border.all(
          color: u.failed
              ? Brand.overdue
              : ok
              ? Brand.completed
              : Theme.of(context).dividerColor,
        ),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(u.file.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12)),
              ),
              InkWell(onTap: onRemove, child: const Icon(Icons.close, size: 16)),
            ],
          ),
          Text.rich(
            TextSpan(
              children: [
                TextSpan(
                  text: '${fmtSize(u.file.length)} · ',
                  style: TextStyle(color: muted(context)),
                ),
                TextSpan(
                  text: status,
                  style: TextStyle(color: color, fontWeight: ok || u.failed ? FontWeight.w600 : null),
                ),
              ],
            ),
            style: const TextStyle(fontSize: 11),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
          if (!ok && !u.failed) ...[const SizedBox(height: 4), LinearProgressIndicator(value: u.progress, minHeight: 3)],
        ],
      ),
    );
  }
}

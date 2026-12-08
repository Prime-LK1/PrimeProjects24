// Text with tappable web links (http(s)://… or www.…), opened in the phone's browser.
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'mentions.dart';

final _urlRe = RegExp(r'''\b(?:https?://|www\.)[^\s<>"']+''', caseSensitive: false);

/// Splits [text] into plain parts and links: (text, url or null). Trailing punctuation
/// and unmatched closing brackets are not part of a link.
List<(String, String?)> splitLinks(String text) {
  final out = <(String, String?)>[];
  var last = 0;
  for (final m in _urlRe.allMatches(text)) {
    var url = m.group(0)!.replaceFirst(RegExp(r'[.,;:!?]+$'), '');
    while (url.isNotEmpty && ')]}'.contains(url[url.length - 1])) {
      final close = url[url.length - 1];
      final open = {')': '(', ']': '[', '}': '{'}[close]!;
      if (open.allMatches(url).length >= close.allMatches(url).length) break;
      url = url.substring(0, url.length - 1);
    }
    if (m.start > last) out.add((text.substring(last, m.start), null));
    out.add((url, url.toLowerCase().startsWith('www.') ? 'https://$url' : url));
    last = m.start + url.length;
  }
  if (last < text.length) out.add((text.substring(last), null));
  return out;
}

/// Mentions + links: (text, url, mentioned user id).
List<(String, String?, String?)> splitRich(String text) {
  final out = <(String, String?, String?)>[];
  var last = 0;
  for (final m in mentionRe.allMatches(text)) {
    if (m.start > last) out.addAll(splitLinks(text.substring(last, m.start)).map((p) => (p.$1, p.$2, null)));
    out.add(('@${m[1]}', null, m[2]));
    last = m.end;
  }
  if (last < text.length) out.addAll(splitLinks(text.substring(last)).map((p) => (p.$1, p.$2, null)));
  return out;
}

Future<void> openLink(String url) => launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication).then((_) {}).catchError((_) {});

class LinkText extends StatefulWidget {
  const LinkText(this.text, {super.key, this.style, this.linkColor, this.mentionColor, this.selectable = false});
  final String text;
  final TextStyle? style;
  final Color? linkColor, mentionColor;
  final bool selectable;

  @override
  State<LinkText> createState() => _LinkTextState();
}

class _LinkTextState extends State<LinkText> {
  final _recognizers = <TapGestureRecognizer>[];

  @override
  void dispose() {
    for (final r in _recognizers) {
      r.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
    final parts = splitRich(widget.text);
    if (parts.every((p) => p.$2 == null && p.$3 == null)) {
      return widget.selectable ? SelectableText(widget.text, style: widget.style) : Text(widget.text, style: widget.style);
    }
    final linkStyle = TextStyle(
      color: widget.linkColor ?? widget.style?.color,
      decoration: TextDecoration.underline,
      decorationColor: widget.linkColor ?? widget.style?.color,
    );
    final span = TextSpan(
      style: widget.style,
      children: [
        for (final (text, url, uid) in parts)
          if (uid != null)
            TextSpan(
              text: text,
              style: TextStyle(
                fontWeight: FontWeight.w700,
                color: widget.mentionColor ?? widget.linkColor ?? widget.style?.color,
                backgroundColor: (widget.mentionColor ?? widget.linkColor ?? Theme.of(context).colorScheme.primary).withValues(alpha: 0.14),
              ),
              recognizer: (TapGestureRecognizer()..onTap = () => showProfileSheet(context, uid, text.substring(1))).also(_recognizers.add),
            )
          else if (url == null)
            TextSpan(text: text)
          else
            TextSpan(
              text: text,
              style: linkStyle,
              recognizer: (TapGestureRecognizer()..onTap = () => openLink(url)).also(_recognizers.add),
            ),
      ],
    );
    return widget.selectable ? SelectableText.rich(span) : Text.rich(span);
  }
}

extension<T> on T {
  T also(void Function(T) f) {
    f(this);
    return this;
  }
}

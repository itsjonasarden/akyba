#!/bin/sh
# Turns release notes in Markdown into the small HTML Sparkle's update window shows. Reads stdin,
# writes one line to stdout, ready to go inside the feed's CDATA.
#
# Only the Markdown release notes use: headings (#), paragraphs, lists (- or 1.), **bold**,
# *italics*, `code` and [links](https://...). Everything is escaped first, so the notes can't
# inject markup, and an escaped > means the text can never close the CDATA early. Links that
# aren't http, https or mailto stay plain text.
#
# Sparkle draws the notes in a web view that follows the Mac's appearance, so the style pairs
# the system's own Canvas and CanvasText colours: readable in light and dark whichever background
# the window gives it. Oxanium is Akyba's font, used when it's installed; the web view runs in its
# own process and doesn't see the font the app bundles, so the system font stands in.
set -eu

printf '%s' '<style>:root{color-scheme:light dark}body{margin:0;padding:10px 14px;background:Canvas;color:CanvasText;font:13px/1.45 Oxanium,-apple-system,system-ui,sans-serif;-webkit-font-smoothing:antialiased}h2,h3,h4{font-weight:600;margin:14px 0 4px}h2{font-size:16px}h3{font-size:14px}h4{font-size:13px}h2:first-child,h3:first-child,h4:first-child{margin-top:0}p{margin:0 0 8px}ul,ol{margin:0 0 8px;padding-left:20px}li{margin:0 0 4px}strong{font-weight:600}a{color:LinkText}code{font:12px ui-monospace,Menlo,monospace}</style>'

sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g; s/"/\&quot;/g' | awk '
# Wraps each match of a marker pair (open, close, both of length n) in tag.
function wrap(s, re, n, tag,    out, inner) {
  out = ""
  while (match(s, re)) {
    inner = substr(s, RSTART + n, RLENGTH - 2 * n)
    out = out substr(s, 1, RSTART - 1) "<" tag ">" inner "</" tag ">"
    s = substr(s, RSTART + RLENGTH)
  }
  return out s
}
function links(s,    out, m, text, url, cut) {
  out = ""
  while (match(s, /\[[^]]*\]\([^) ]*\)/)) {
    m = substr(s, RSTART, RLENGTH)
    cut = index(m, "](")
    text = substr(m, 2, cut - 2)
    url = substr(m, cut + 2, length(m) - cut - 2)
    if (url ~ /^(https?:|mailto:)/) out = out substr(s, 1, RSTART - 1) "<a href=\"" url "\">" text "</a>"
    else out = out substr(s, 1, RSTART - 1) text
    s = substr(s, RSTART + RLENGTH)
  }
  return out s
}
# Code spans are set aside first, so the markers inside them stay as written.
function inline(s,    out, n, i, held) {
  out = ""; n = 0
  while (match(s, /`[^`]+`/)) {
    held[++n] = "<code>" substr(s, RSTART + 1, RLENGTH - 2) "</code>"
    out = out substr(s, 1, RSTART - 1) "\001" n "\002"
    s = substr(s, RSTART + RLENGTH)
  }
  s = links(out s)
  s = wrap(s, "\\*\\*[^*]+\\*\\*", 2, "strong")
  s = wrap(s, "__[^_]+__", 2, "strong")
  s = wrap(s, "\\*[^* ][^*]*\\*", 1, "em")
  for (i = 1; i <= n; i++) {
    while (match(s, "\001" i "\002")) s = substr(s, 1, RSTART - 1) held[i] substr(s, RSTART + RLENGTH)
  }
  return s
}
function flush_paragraph() { if (para != "") { printf "<p>%s</p>", inline(para); para = "" } }
function flush_item() { if (item != "") { printf "<li>%s</li>", inline(item); item = "" } }
function close_list() { flush_item(); if (list != "") { printf "</%s>", list; list = "" } }
function open_list(kind) {
  flush_paragraph(); flush_item()
  if (list != kind) { close_list(); printf "<%s>", kind; list = kind }
}
/^[[:space:]]*$/ { flush_paragraph(); flush_item(); next }
/^#+ / {
  flush_paragraph(); close_list()
  level = index($0, " ") - 1
  sub(/^#+ +/, ""); sub(/ +#*$/, "")
  tag = level <= 1 ? "h2" : level == 2 ? "h3" : "h4"
  printf "<%s>%s</%s>", tag, inline($0), tag
  next
}
/^[-*+] / { open_list("ul"); sub(/^[-*+] +/, ""); item = $0; next }
/^[0-9]+[.)] / { open_list("ol"); sub(/^[0-9]+[.)] +/, ""); item = $0; next }
# An indented line goes on with the item above it.
list != "" && /^[[:space:]]+[^[:space:]]/ { sub(/^[[:space:]]+/, ""); item = item (item == "" ? "" : " ") $0; next }
{ close_list(); sub(/^[[:space:]]+/, ""); para = para (para == "" ? "" : " ") $0 }
END { flush_paragraph(); close_list() }
'

#!/bin/sh
# Turns release notes in Markdown (`## Heading` and `- item` lines) into the small HTML Sparkle's
# update window shows: headings, lists, paragraphs. Reads stdin, writes stdout.
sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g' | awk '
/^## / { if (open) { print "</ul>"; open = 0 } sub(/^## /, ""); print "<h3>" $0 "</h3>"; next }
/^- / { if (!open) { print "<ul>"; open = 1 } sub(/^- /, ""); print "<li>" $0 "</li>"; next }
/^[[:space:]]*$/ { next }
{ if (open) { print "</ul>"; open = 0 } print "<p>" $0 "</p>" }
END { if (open) print "</ul>" }
' | tr -d '\n'

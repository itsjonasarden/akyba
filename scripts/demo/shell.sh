#!/bin/sh
# The shell `pnpm demo` gives its panes: each of the first five shows something an agent might
# have printed, then hands over to a plain shell with a short prompt, so the panes stay real
# terminals and nothing of your own shell's setup shows.
sh "$(dirname "$0")/pane.sh"
PS1='\W $ ' exec /bin/sh

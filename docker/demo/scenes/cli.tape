# The event log, the FAQ at the command line, JSON for scripts.
# setup: make-lab local
Type "code-sync log -n 8"
Enter
Sleep 2s
Screenshot log.png
Type "clear"
Enter
Sleep 300ms
Type "code-sync faq stash"
Enter
Sleep 2s
Screenshot faq.png
Type "clear"
Enter
Sleep 300ms
Type "code-sync status --json | jq -c '.data[] | {name, state, dirty, ahead: .git.ahead}'"
Enter
Sleep 2s
Screenshot json.png
Sleep 1s
Type "clear"
Enter
Sleep 300ms

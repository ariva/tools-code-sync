# The plan first, then the run: clean clones are fast-forwarded, the
# dirty one asks once what to do.
# setup: make-lab upstream
# setup: make-lab local
Type "code-sync --dry sync"
Enter
Sleep 2500ms
Screenshot sync-dry.png
Type "clear"
Enter
Sleep 300ms
Type "code-sync sync"
Enter
Sleep 2500ms
Screenshot sync-dirty.png
Enter
Sleep 3s
Screenshot sync.png
Sleep 1s
Type "clear"
Enter
Sleep 300ms

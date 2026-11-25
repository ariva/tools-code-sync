# A sync from the dashboard: the progress popup, the changelog of what
# arrived, the history of runs.
# setup: make-lab upstream
Type "code-sync"
Enter
Sleep 2s
Type "S"
Sleep 2500ms
Screenshot dashboard-progress.png
Type "c"
Sleep 1800ms
Screenshot dashboard-changelog.png
Escape
Sleep 500ms
Escape
Sleep 500ms
Type "H"
Sleep 1500ms
Screenshot dashboard-history.png
Escape
Sleep 500ms
Type "q"
Sleep 1s
Type "clear"
Enter
Sleep 300ms

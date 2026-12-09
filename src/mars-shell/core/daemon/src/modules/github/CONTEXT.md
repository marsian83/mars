# github

`github` (INTERFACE 3.25f) signs the person in to GitHub through `gh` (package `github-cli`,
an optional one), so `git push` over https works. Only the Welcome's row uses it.

- The account is `gh config get -h github.com user`: a local read of gh's hosts file (about
  35 ms, works offline), exit 1 when signed out. `gh auth status` lost: it asks api.github.com
  to check the token and offline reports an error. Being cheap, the account is read before the
  first publish, again for each new follow and after a sign-in. Reads run in a task, one at a
  time (a read asked while one runs starts when it ends, so an older answer never lands last),
  under a 5 s limit; one that fails reads as signed out.
- `gh auth login --web` with stdin closed (no TTY) asks for no Enter and opens no browser: it
  copies the code to the clipboard itself, says the code and the URL on stderr, then polls
  GitHub until the code is approved (exit 0) or runs out (about 15 minutes, "authentication
  timed out", non-zero). It refuses to log in while `GH_TOKEN` or `GITHUB_TOKEN` is set, so
  the login runs without them. gh's wording has changed between versions: the code is the one
  `XXXX-XXXX` word on a line naming the one-time code, and the URL the first `https://` word
  on a later line whose host is github.com, the only URL handed to the browser.
- gh's exit is waited on beside its stderr: something it started could keep stderr open.
- `signing_in` is `{}` until the code and URL are known, so the row can spin meanwhile, and
  `{finishing: true}` (settling) from an approval or a stop until its task has landed, so the
  row never offers "Sign in" while a gh may still be saving a login. A read started before a
  settle landed is dropped (reads carry the generation they began in): it could say signed out
  after the settle saw the login.
- A sign-in nobody follows any more is stopped, as an enrolment is (the row keeps following
  while the window is open). A stop kills and reaps gh, then reads the account: gh may have
  saved the login between the approval and the kill, and that login gets `setup-git` as an
  approved one does. A login found any other way is left as it is. Known and accepted: a Cancel
  after approval while gh is still saving the token (a locked keyring) can end signed out.
- The token stays where gh keeps it (the keyring, or its hosts file); core never reads it.

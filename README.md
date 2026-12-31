# Axio

Axio is a terminal coding agent in development at Umbral. It reads your
code, proposes edits and commands, and records sessions for later use.
By default it asks before changing files or running commands. Your
permission rules can allow or deny those actions in advance.

This rewrite starts a new version series. Its alphas are opt-in
prereleases that install beside earlier releases
([install the alpha](#install-the-alpha)). Settings and sessions from
releases before `0.1.0-alpha.1` are not migrated. An
[update from one alpha to the next](#update-go-back-or-remove) keeps
yours. Working names in the documentation may still change.
To build from source, run `cargo build --release --locked` in this
repository and run `target/release/axio`. Keep the output of
`git rev-parse HEAD` for bug reports. Use [`just build`](#try-it-on-real-work)
to embed the revision in `--version`. `ax` is the intended shortcut. This
repository does not install it or replace an existing executable.

Start with [your first task](docs/guides/first-task.md) or
[troubleshooting](docs/guides/troubleshooting.md).

On macOS, Linux and Windows, you can also [build Axio Desktop](apps/desktop/README.md)
to [browse folders](apps/desktop/docs/editor.md#browse-files), create files,
[step through search results across files](apps/desktop/docs/search.md#find-in-project),
jump from a Git patch to a line and return to your previous selection.
[Start a task in a worktree](apps/desktop/docs/worktrees.md#start-a-task-in-a-worktree)
and compare your work with a local branch. [Review a past commit](apps/desktop/docs/changes.md#review-a-commit)
without checking it out. Review a whole file before
[staging it and committing locally](apps/desktop/docs/changes.md#stage-and-commit), then
[push your branch and open a pull request](apps/desktop/docs/changes.md#push-and-open-a-pull-request).
[Split the terminal](apps/desktop/docs/terminal.md#terminal-and-shortcuts) to watch
one shell while you work in another.
Add a patch or selection to a draft, or [drop project files into the
prompt](apps/desktop/docs/chats.md#insert-a-file-path) to insert their names.
Run two read-only turns in
separate chats or [review individual edits and commands](apps/desktop/docs/chats.md#ask-about-a-project)
in one chat. [Review and undo the latest turn’s file edits](apps/desktop/docs/chats.md#review-this-turn)
before asking the next question. Try the [sample project](apps/desktop/README.md#try-it-without-a-provider)
without signing in.

[Find](apps/desktop/docs/search.md#find-in-a-file-review-or-conversation) can reach
earlier questions and replies across pages of a long chat. You can opt
into [draft and layout recovery](apps/desktop/docs/recovery.md#opt-in-to-project-recovery)
per project, [resume a remembered project](apps/desktop/docs/recovery.md#resume-a-project)
and [remember pins, custom names and archived chats](apps/desktop/docs/chats.md#return-to-a-chat)
separately. [Save all edited files](apps/desktop/docs/editor.md#save-all-files-and-resolve-conflicts)
or [review, reorder and remove follow-ups](apps/desktop/docs/queues.md#queue-follow-ups)
before sending. After a failed turn, you can queue the current draft
and bring the previous prompt back for editing in one step.
Find [keyboard shortcuts](apps/desktop/docs/settings.md#navigate-from-the-keyboard)
in Settings. On macOS and Linux you can switch on
[notifications for when an agent needs you](apps/desktop/docs/notifications.md#get-a-notification-when-an-agent-needs-you)
there too.
[Hold a key to dictate](apps/desktop/docs/voice.md#dictate-into-a-prompt) a prompt on
your device. For [local conversations and spoken replies](apps/desktop/docs/voice.md#local-voice-in-the-regular-app),
build with `--with-voice`. You can [package a local build](apps/desktop/docs/building.md#local-development-packages)
with its matching CLI. The first alpha's archives contain only the CLI.
From `0.1.0-alpha.2` there is also [an app for Mac](#axio-desktop-on-a-mac).

Run `axio --help` for common tasks or `axio COMMAND --help` for
examples and options, such as `axio sessions export --help`. You can
also look up a topic with `axio help auth set`.

## Install the alpha

Alphas are opt-in prereleases on the [releases page](https://github.com/umbral-au/axio/releases)
for macOS on Apple silicon, Linux on x86-64 and Windows on x86-64. These
steps install `0.1.0-alpha.3`. If you use the app from `0.1.0-alpha.2`,
update it, because [Stop could come too late](CHANGELOG.md) there. In the
app of `0.1.0-alpha.3`, [a key or a click can do something you didn't
mean](CHANGELOG.md). The next alpha, `0.1.0-alpha.4`, corrects that. It is
not published yet. The older `0.1.0-alpha.1` has no Mac app, and its Mac
command is unsigned.

Check each download against the release's `SHA256SUMS`, which shows that
the file is the one the release published, not who built it. From
`0.1.0-alpha.2`, Mac files are published only once they are signed and
Apple has approved them. The Linux and Windows archives are unsigned
([verify a download](docs/alpha.md#verify-a-download)).

Install it as `axio-alpha`, beside any `axio` or `ax` from an earlier
release, which it never replaces. If a download or its check fails,
nothing is installed: delete the files and run the steps again.

On macOS:

```sh
version=0.1.0-alpha.3
name="axio-$version-aarch64-apple-darwin.tar.gz"
url="https://github.com/umbral-au/axio/releases/download/v$version"
curl -fLO "$url/$name" &&
  curl -fLO "$url/SHA256SUMS" &&
  shasum -a 256 --check --ignore-missing SHA256SUMS &&
  mkdir -p "axio-$version" ~/.local/bin &&
  tar -xzf "$name" -C "axio-$version" &&
  mv "axio-$version/axio" ~/.local/bin/axio-alpha
```

On Linux you need OpenSSL 3, and the file needs glibc 2.35 or later. So it
runs on Ubuntu 22.04 and Debian 12, and on later versions of both:

```sh
version=0.1.0-alpha.3
name="axio-$version-x86_64-unknown-linux-gnu.tar.gz"
url="https://github.com/umbral-au/axio/releases/download/v$version"
curl -fLO "$url/$name" &&
  curl -fLO "$url/SHA256SUMS" &&
  sha256sum --check --ignore-missing SHA256SUMS &&
  mkdir -p "axio-$version" ~/.local/bin &&
  tar -xzf "$name" -C "axio-$version" &&
  mv "axio-$version/axio" ~/.local/bin/axio-alpha
```

On both, `~/.local/bin` must be on your `PATH`. Give the alpha its own
`AXIO_DIR`, so its settings, keys and sessions stay apart from any
other build, by adding this line to your shell's startup file, such as
`~/.zshrc` or `~/.bashrc`:

```sh
alias axio-alpha='AXIO_DIR="$HOME/.local/share/axio-alpha" axio-alpha'
```

The first time you run a copy that a browser downloaded, macOS checks its
signature and Apple's approval online. If it refuses, see
[the macOS quarantine flag](docs/alpha.md#the-macos-quarantine-flag).

On Windows, in PowerShell:

```powershell
& {
    $ErrorActionPreference = "Stop"
    $version = "0.1.0-alpha.3"
    $name = "axio-$version-x86_64-pc-windows-msvc.zip"
    $url = "https://github.com/umbral-au/axio/releases/download/v$version"
    Invoke-WebRequest "$url/$name" -OutFile $name
    Invoke-WebRequest "$url/SHA256SUMS" -OutFile SHA256SUMS
    $expected = (Select-String -Path SHA256SUMS -SimpleMatch "  $name").Line.Split(" ")[0]
    if ((Get-FileHash $name -Algorithm SHA256).Hash -ne $expected) { throw "Checksum mismatch" }
    Expand-Archive -Force $name -DestinationPath "axio-$version"
    $bin = "$env:LOCALAPPDATA\Programs\axio-alpha"
    New-Item -ItemType Directory -Force $bin | Out-Null
    Move-Item -Force "axio-$version\axio.exe" "$bin\axio-alpha.exe"
}
```

Then open your PowerShell profile:

```powershell
if (!(Test-Path $PROFILE)) { New-Item -Force $PROFILE | Out-Null }
notepad $PROFILE
```

Add this function to it, which gives the alpha its own `AXIO_DIR` for each
run, and open a new window. If PowerShell then says that running scripts is
disabled, allow your own with
`Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.

```powershell
function axio-alpha {
    $env:AXIO_DIR = "$env:LOCALAPPDATA\axio-alpha"
    try { & "$env:LOCALAPPDATA\Programs\axio-alpha\axio-alpha.exe" @args }
    finally { Remove-Item Env:AXIO_DIR }
}
```

Use `axio-alpha` in place of `axio` in every example. Its help and
resume commands already say `axio-alpha`.

### Axio Desktop on a Mac

You need a Mac with Apple silicon and macOS 15 or later. Download the app
beside the same `SHA256SUMS`, check it and unpack it:

```sh
version=0.1.0-alpha.3
name="axio-desktop-$version-aarch64-apple-darwin.zip"
url="https://github.com/umbral-au/axio/releases/download/v$version"
curl -fLO "$url/$name" &&
  curl -fLO "$url/SHA256SUMS" &&
  shasum -a 256 --check --ignore-missing SHA256SUMS &&
  ditto -x -k "$name" .
```

Open the new `Axio Alpha` folder and move **Axio Alpha** to your
Applications folder. It replaces an earlier Axio Alpha, but no other Axio
app or command, and uses the `axio` inside it. To connect a model, open the
app and [sign in with ChatGPT](apps/desktop/docs/settings.md#sign-in-with-chatgpt) or
[save an API key](apps/desktop/docs/settings.md#save-a-providers-key).

The app's settings and chats are in Axio's usual folders,
`~/.config/axio` and `~/.local/share/axio`, apart from the folder that the
alias above gives the command. So the app does not list chats you made
with that alias, and you connect a model in each. [Axio Desktop](apps/desktop/README.md)
describes the newest source, which can have more than the download. The
download has no spoken replies, voice conversations or sample project. For
those, [build it from source](apps/desktop/docs/voice.md#local-voice-in-the-regular-app).

### Update, go back or remove

**Update.** Close any open Axio, then follow the install steps again with
the new version. It replaces only `axio-alpha` or the app. Settings,
project trust, saved keys and chats stay where they are. From
`0.1.0-alpha.4`, Return sends from the app's message box. To make new lines
with it as before, choose **Settings → General → [Return
key](apps/desktop/docs/chats.md#choose-what-return-does)**. On a Mac, macOS
may ask whether the signed `axio` may use a key that the unsigned
`0.1.0-alpha.1` saved. Allow it to keep using that key. Before you leave
`0.1.0-alpha.1`, rename any endpoint of your own called `chatgpt` in
`user-settings.json`, and use its new name in `model` and in
`compaction.thresholds`.

**Go back.** Follow the install steps with the earlier version. Chats and
settings stay in place, and what the earlier version does not know comes
back when you update again. Before you go back, let your agents finish or
stop them, since an earlier version may not be able to read their turns.
While you use the app from `0.1.0-alpha.3`, your chats, their names and
pins, drafts and queued messages stay as they are, and:

- A key or a click can do something you didn't mean, as
  [the changelog](CHANGELOG.md) describes.
- Return makes a new line in the message box, and ⌘Return sends.
- Your other settings count there too, but the app keeps a new choice only
  once you choose **Save window, editor and dictation preferences** in its
  Settings. That also drops your choice for Return, so Return sends again
  after the next update.
- You can't remove or set up worktrees. The files and the command you chose
  for new ones stay saved, but the app doesn't use them.

While you use `0.1.0-alpha.2`, all of these points hold too, and:

- If you press **Stop** in the app just after you allowed an action, the
  action can still run.
- Pictures you sent and web searches are missing from their chats, and the
  model no longer sees the pictures. The replies stay.
- The app forgets the names, pins and archive choices that you gave chats
  more than seven days ago. Those do not come back.
- The app has no dictation, and you connect a model
  [in a terminal](#sign-in-with-chatgpt).
- On Linux the command needs glibc 2.39, so Ubuntu 24.04 or Debian 13.

While you use `0.1.0-alpha.1`, the same holds for the command, and there is
no Mac app:

- A message you sent while Axio was working is missing from that chat,
  and the model no longer sees it.
- A default model that starts with `chatgpt:` is refused. Choose another.
- A project's own ask and deny rules apply only once you trust its folder.
- On a Mac the command is unsigned
  ([the macOS quarantine flag](docs/alpha.md#the-macos-quarantine-flag)).

**Remove.** Run `axio-alpha auth list`, then `axio-alpha auth remove PROVIDER`
for each saved key and `axio-alpha auth logout chatgpt` if you signed in.
On macOS and Windows, keys are in the system's own store, so deleting
folders leaves them there. Then delete the program,
`~/.local/bin/axio-alpha` or `%LOCALAPPDATA%\Programs\axio-alpha`, and the
line you added to your startup file.

Before you delete **Axio Alpha**, open it once more. If agents are still at
work, quit and choose **Stop them**, since they would go on without the app.
The app also keeps its own keys. Run these, with `auth remove` once for each
provider that the first one lists:

```sh
"/Applications/Axio Alpha.app/Contents/Helpers/axio" auth list
"/Applications/Axio Alpha.app/Contents/Helpers/axio" auth remove PROVIDER
"/Applications/Axio Alpha.app/Contents/Helpers/axio" auth logout chatgpt
```

Your settings and chats stay in the folder the alias names,
`~/.local/share/axio-alpha` or `%LOCALAPPDATA%\axio-alpha`. The app's stay in
`~/.config/axio` and `~/.local/share/axio`, with any unencrypted copies of
drafts you chose to keep in `desktop` there. Delete those folders too if you
no longer want them. Other Axio builds may use the app's folders and keys.

## Choose a model

Set a model with `--model ID`, the `AXIO_MODEL` variable or a settings
file. A colon separates the provider from its model id. Axio refuses
an unknown provider. For an OpenAI id such as `ft:example`, write
`openai:ft:example`.

| Provider | Model id | Authentication |
| --- | --- | --- |
| ChatGPT plan | `chatgpt:ID` | `axio auth login chatgpt` |
| OpenAI Responses | `ID` or `openai:ID` | `OPENAI_API_KEY` |
| Anthropic Messages | `anthropic:ID` | `ANTHROPIC_API_KEY` |
| OpenCode Go | `opencode-go:deepseek-v4.1-flash` or `opencode-go:ID` | `OPENCODE_GO_API_KEY` |
| An endpoint in your user settings | `NAME:ID` | Its `key_variable`, if any |

Run `axio auth set opencode-go` to type a key with input hidden. Use
`openai` or `anthropic` for the other built-in providers. For automation,
`auth set PROVIDER --stdin` reads one line from a pipe. `axio auth list`
shows sources and `axio auth remove PROVIDER` removes the local copy.
A configured environment key takes precedence. Saving a key makes no
request. Check setup offline with `axio doctor`. Inspect effective settings
with `axio config` or trace a single value with `axio config get model --json`.
Use `/config` inside a session to include its overrides. To save a
default for future sessions, use `axio config set --user reasoning high`.
Remove that default with `axio config unset --user reasoning`.

Keys are scoped to the data directory. Axio uses macOS Keychain,
Windows Credential Manager or a private plaintext file on Linux.
Commands running as your user can read that file. A system store error
never switches to file storage. Custom endpoints use their own variables.

### Sign in with ChatGPT

From `0.1.0-alpha.2`, run these commands in a terminal on the machine
with your browser. If you have only the Mac app, `axio` stands for
`"/Applications/Axio Alpha.app/Contents/Helpers/axio"`.

On macOS, your first ChatGPT sign-in uses private files by default.
Programs running as you can read both the key and the account file.
To use Keychain instead, run `axio auth storage chatgpt keychain`
before signing in. Existing ChatGPT accounts keep their storage setting.

```sh
axio auth login chatgpt
axio models --provider chatgpt
```

Continue with ChatGPT in your browser and approve plan access for Axio.
Return to your terminal to confirm which account is active. Keep the
callback URL private. Ctrl+C cancels the sign-in. From `0.1.0-alpha.3`, a
[button in Axio Desktop](apps/desktop/docs/settings.md#sign-in-with-chatgpt) does all of
this.

Choose a listed `chatgpt:ID` with `/model` or pass the full name to
`axio --model`. Login leaves your default alone.
To make a listed model your default, use
`axio config set --user model chatgpt:ID` with its actual ID.

Only the `chatgpt:` prefix uses your ChatGPT plan or credits.
`openai:ID` and bare IDs still use the API key. Axio never switches
between the two on failure. [Manage usage](https://chatgpt.com/settings/usage)
to check plan or app limits. The provider sets output limits for plan
requests. Axio reports tokens without estimating an API charge.
If you already have a custom endpoint named `chatgpt`, Axio refuses its
models until you rename it in `user-settings.json` and use the new name
in `model`.

`axio auth list` shows numbered accounts and which one is active.
Use `axio auth login chatgpt --new` for another account or workspace.
Use `axio auth login chatgpt NUMBER` to authorize a saved account
again and refresh its model list. Select the model again in open
sessions after switching accounts. `axio auth logout chatgpt` signs
out the active account. Append a number to sign out a different one.
Axio tries to revoke access and removes the local tokens. If revocation
cannot be confirmed, disconnect Axio in ChatGPT settings.

Axio encrypts account records in the data folder and checks for account
changes and sign-out on each request. On Linux, the key is in a private
file. On Windows, it is in Credential Manager.

On macOS, `axio auth storage chatgpt` shows the current setting without
unlocking the account. If it shows `keychain` and you want to avoid
prompts on later launches, run `axio auth storage chatgpt file` and type
`file` to confirm. Keychain may ask for access during the switch. To
switch back, run `axio auth storage chatgpt keychain` and type `keychain`.
All ChatGPT accounts in this data folder switch together. Your sign-in
and API keys stay intact.

**Keep the credentials directory private.** On Linux and in macOS file
mode, anyone with a copy of both files can recover the tokens.

### Custom endpoints

An endpoint is a server that speaks the Chat Completions API, such as a
gateway or a model server on your machine. Define it in
`user-settings.json`, with the models it serves. Axio does not create
the file. Make it at `~/.config/axio/user-settings.json` on macOS and
Linux or `%APPDATA%\axio\user-settings.json` on Windows. If you set
`AXIO_DIR`, make it directly in that folder. `axio doctor` shows the
path it looks for, also before the file exists:

```json
{
  "model": "local:coder",
  "endpoints": {
    "local": {"base_url": "http://127.0.0.1:8080/v1", "models": ["coder"], "local": true},
    "gateway": {
      "base_url": "https://gateway.example.test/v1",
      "models": ["model-a"],
      "key_variable": "GATEWAY_API_KEY"
    }
  }
}
```

An endpoint must use HTTPS unless it is marked `"local": true`. A local
endpoint may use plain HTTP, connects only to loopback addresses and
never receives `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`,
`OPENCODE_GO_API_KEY` or another
endpoint's key. Without `key_variable` it sends no key. A project's
settings can choose one of these models but cannot define an endpoint.
Give a model its context window with `"context_windows": {"coder":
32768}` in its endpoint, so Axio can show how full the context is and
compact it before it overflows.

### Reasoning level

Choose how much the model reasons with `--reasoning LEVEL`, the
`reasoning` setting or `/reasoning LEVEL` in a session: `off`,
`minimal`, `low`, `medium`, `high`, `xhigh` or `max`, or `default` for
the model's own. `/reasoning` shows the levels the model has and the
one in effect. A level the model lacks becomes the nearest it has, with
a notice. Axio sends a level only where its bundled model list, or an
endpoint's `"reasoning"` list such as `["low", "medium", "high"]`, says
which levels the model accepts; otherwise the model uses its default
and a notice says so.

## Work in a session

Run `axio` in a terminal to open an interactive session. Type a prompt
and press Enter. Answers render as Markdown as they stream, with
headings, lists, code and tables fitted to the window, and links that
show where they go. By default, Axio asks before changing files or running commands,
showing each edit as a diff and each command it would run. Keys typed
as a review opens go into the draft. Backspace removes them.
The status row shows the active model and, when available and space
allows, context use, estimated spend and the folder. A running
command shows its latest lines and how long it has run. Esc stops a
running command and the turn goes on. While a reply comes in, Esc stops
the turn, as Ctrl+C does at any time. Ctrl+O opens the details of a
finished call, including its bounded result, and Ctrl+D or Ctrl+C
twice exits. Type `/` for local commands. `/status` shows the workspace,
model and resume command. `/usage` shows the latest breakdown and
session totals. `/exit` closes an idle session.

While Axio works, Enter queues a follow-up. `/queue` counts waiting
prompts. `/queue edit` returns all of them to your draft in order.
`/stop` cancels the turn and brings queued work back to the editor.

Type `@` to pick a file in this folder. Reopening the picker refreshes
the list in the background, including changes made in other editors.
Sending `@path` or
`@path:10-40` attaches that file, or those lines, as a read.
Quote paths with spaces, as in `@"my notes/plan.md":10-40`.
Press Ctrl+G while idle to choose a provider without losing a draft.
Use ↑ and ↓ beyond the draft's lines to recall prompts on this branch.
Ctrl+R searches them. Enter fills the editor and Esc cancels the search.

Use `/permissions` to inspect the approval rules that apply. Use
`/undo list` to choose a change set and review the files before
restoring them. Undo leaves changes made by shell commands alone.

`/provider` opens
the provider list. Select a provider to see its models. Enter adds a
missing built-in key at a hidden prompt. Switch columns with Tab or
the left and right arrows. Type to filter, then press Enter on a model
to use it for this session or Ctrl+S to save it as your default.
`/model` opens the same picker at your current model.
`axio --model ID` chooses one at
launch. `/new` starts a new session and keeps the current one to
resume. `/resume` lists this
folder's other sessions to continue one, `/branch` goes back to
before an earlier prompt to revise it, `/compact` summarises older
work, with an optional note on what to keep, and `/reasoning` shows or
changes the reasoning level. Near a known model's context limit, a turn
summarises older work on its own before its next request and says so.

## Try it on real work

Keep an evaluation build apart from the checkouts you develop in, so
the version you use stays put while the code changes. From a checkout:

```sh
git worktree add --detach ../axio-eval origin/main
cd ../axio-eval
just build
```

`target/release/axio --version` then names the commit it was built
from, which belongs in every bug report. Run it by its full path, or
define an alias of your own. `AXIO_DIR` gives it one folder for its
settings, instruction file, sessions and trust decisions, apart from
any other install:

```sh
alias axio-eval='AXIO_DIR="$HOME/.local/share/axio-eval" /path/to/axio-eval/target/release/axio'
```

Use `axio-eval` in place of `axio` in every example and resume command.
The binary cannot see the shell alias. Recreate it in each new shell.
The evaluation build leaves your installed executables and `PATH` alone.
To move to a newer commit, run `git fetch` and
`git switch --detach origin/main` in the evaluation checkout, then
`just build` again.

## Run one task

`axio ask "Fix the failing test"` runs one task without a terminal. The
prompt can also be the first line of stdin. Use `axio -p` or
`axio --print` to read a whole pipe as one prompt, including internal
line breaks. End the pipe to submit it. The limit is 65,536 bytes
excluding one final LF or CRLF. Both forms take the same options and
single prompt argument as `ask`.

Answer text goes to stdout and diagnostics to stderr, including a line
for each call, such as `Ran cargo test · done in 4.2 s`. With `--json`,
only a refused call has a line there. If the answer does not end its
last line, Axio does. By default, reads inside the working
directory run and every other call needs approval, which a headless run
cannot give, so it refuses them and says how to allow each. Rules widen
or narrow that:

```sh
axio ask --allow edit_file --allow "shell:cargo test *" "Fix the failing test"
```

`--ask` and `--deny` add the other kinds of rule, and deny wins over ask
and ask over allow. `--json` writes events as JSON Lines (experimental).
Exit codes are 0 for success, 1 for a failure, 2 for a usage or input
error and 130 when interrupted. A script can also run tasks in the
background with `&`. On macOS and Linux, Ctrl+C leaves those running, so
use `kill` to stop one.

By default a completed turn can exit 0 even if a tool failed or was
refused. Use `axio ask --strict` or `axio -p --strict` to exit 1 if any
tool call did not succeed or command cleanup was incomplete. The run
still finishes and keeps completed edits. A successful retry does not
clear an earlier failure. In the last JSON line, compare `turn_outcome`
with `outcome` and inspect `tool_calls`, `refusals` and `cleanup`.

## Usage and cost

After each turn, Axio shows the tokens it used and an estimated cost,
such as `1,250 tokens in (730 cached) · 101 out · ~$0.0037`. Once a
session has earlier turns, each line adds its cost so far, and an
interactive session shows its total on exit. `axio ask` writes the line
to stderr, and its `--json` events carry the same counts and costs.
Estimates use prices bundled with Axio for the OpenAI and Anthropic
models it knows, each recorded with its source page and the date it was
checked; your provider's bill is authoritative. A model without bundled
prices has no cost estimate. The interactive turn line omits missing
prices. Check `/usage`, the exit summary or `axio ask` for an explicit
`cost unknown`.

The line ends with how much of the model's context window the
conversation fills, from the latest reply's count, such as `context
529 of 2,000 tokens (26%)`. An estimate starts with `~`. When the window
is unknown, the interactive line shows only the token count.
`/usage` and `axio ask` spell out `estimated` and `window unknown` when
applicable. With `--json` the result's `context` carries the same
value. When a provider refuses a request as too long for the model
before replying, Axio compacts the conversation once, says so, and
sends the request again; if it is still too long, the turn ends.

## Sessions

Sessions live in Axio's data folder. If you set `AXIO_DIR`, use the same
value when resuming. `--continue`
continues the latest session in the current folder, `--session ID`
continues a session by its id, a unique start of it or its log path,
and `--new-session ID` starts one with an unused id. Each works with
`axio` and `axio ask`. For a session from another folder, `axio ask`
exits 2. Run it in the original folder or use `axio --session ID` to
review both paths and confirm. Continuing here leaves the recorded
folder unchanged, so Axio asks again next time.

`axio sessions` lists the current folder's sessions, newest first, with
their ids, when each was last written, their turns and first prompts.
`--search TEXT` keeps those with a prompt that contains the text.
Add `--search-in messages` to search redacted questions and replies on
the active branch instead. With `--json`, each result then includes the
speaker and a short excerpt. Use `--search-stdin` in place of
`--search TEXT` to keep the phrase out of command arguments.
`--offset N` skips N matching sessions before applying `--limit N`
(50 by default). For example, `axio sessions --offset 50` lists the next
page. Add `--json` for one object per session. Lists and paged exports
exclude session IDs that Axio would need to redact.

`axio sessions export ID` writes Markdown to stdout. Use `--latest` in
place of the ID for the latest session here. Add `--full` for each tool
call's arguments and output or `--output FILE` to write a new file.
`axio sessions export ID --json` writes a transcript with message roles
to stdout only, for a session in the current folder. Both formats redact
credentials and omit reasoning, settings and the session's environment.
Neither command opens a connection.

For long transcripts, add `--page latest` with an exact ID, then
use the returned snapshot with `--page N --snapshot TOKEN` to read
an earlier page. Use `--page all --snapshot TOKEN` for
[one JSON line per page](docs/architecture/sessions.md#listing-and-export).

From `0.1.0-alpha.3`, `axio sessions delete ID` shows what deleting a session
of this folder would take with it and deletes nothing yet. It prints the command that
goes ahead. That command deletes the session for good, with its pictures,
saved output and the file versions kept for undo, unless the session
changed since or is in use. What another session uses stays, and Axio
never touches your project files. Your provider can still have a copy of
what you sent. Axio Desktop keeps a chat's name, draft and queued
follow-ups, so delete a chat
[there](apps/desktop/docs/chats.md#delete-a-chat) if you use it.

`axio runs` lists the turns that Axio Desktop started and that have not
ended, in every project, also after you closed it. Each row shows how
long the turn has worked, or waited for your answer, and what it does,
such as `running a command`. A turn that Axio cannot check is `unknown`:
it may have ended or still be working. The list shows no prompt, command
or file. Add `--json` for one object per turn. `axio runs stop ID` ends one
turn and saves its chat. Answer its questions in Desktop.

## Settings and project trust

`axio config set --user NAME VALUE` and `axio config unset --user NAME`
change just `model`, `reasoning` or `turn.max_steps` in your user file.
They keep other settings and print the value that applies here, so you
can see if a project or environment override still wins. Add `--json`
for the same output as `config get NAME --json`. These commands work
offline and leave project files and trust decisions alone.

Settings are JSON files. `user-settings.json` sits in `~/.config/axio`
(`%APPDATA%\axio` on Windows), beside a personal `AGENTS.md`. If you
set `AXIO_DIR` to an absolute path, Axio looks for both files directly
in that folder and stores its session data there too. A
project's `.axio/project-settings.json` and `.axio/local-settings.json`
can choose the model and reasoning level and add ask and deny rules,
never allow rules or endpoints. The rules apply straight away, since
they only make Axio stricter. The rest applies only after you trust the
folder. `axio` asks once, and again when what those files would apply
changes. Answering no turns the rules off too. A refusal by a project's
rule names its file. Your own settings can also set
`compaction.thresholds`, the context use in tokens at which a model's
turns compact on their own, which wins over the threshold a model's
window gives, and `turn.max_steps`, the most requests one turn may send:
200 by default, 1 to 1,000, or `axio ask --max-steps N` for one run.
`AXIO_MODEL` and flags
override every file. Requests also carry the project's `AGENTS.md`
files, from the repository root to the working directory, and a short
note of where the session started: the folder, operating system,
shell, date, model, what runs without approval and the Git branch. In a
trusted project, Axio also runs Git, with the project's hooks and
filters switched off, to summarise the working tree.

`axio providers` lists providers, key availability and model counts,
and how to sign in to ChatGPT if you have not.
Try `axio models --provider opencode-go --ready flash` to narrow the
catalogue by provider, local readiness and name. A configured key
does not guarantee account access. `axio doctor`
checks the folders, settings files, project trust, default model, its
key and your endpoints, and gives a fix for each problem. All three read
settings, the environment and saved credentials without printing keys
or making requests. `--json` writes one object per line.

## Development

Start with the [architecture](docs/architecture.md), [roadmap](docs/roadmap.md)
and [performance plan](docs/performance.md). The [vision](docs/vision.md),
[capability specification](docs/capabilities/README.md),
[target architecture](docs/target-architecture.md) and
[interaction design](docs/interaction.md) describe where Axio is going.
The owner's [decisions](docs/decisions.md) settle the choices they left
open.

The [CLI](apps/cli/src/main.rs) uses the [turn engine](crates/axio-core/src/lib.rs),
the [runtime](crates/axio-runtime/src/lib.rs) and the
[terminal renderer](crates/axio-term/src/lib.rs). The runtime owns
providers, tools and session storage. Two codec packages handle
OpenAI Responses and Chat Completions, and Anthropic Messages.

GitHub Actions runs the [checks](.github/workflows/ci.yml) on Linux,
macOS and Windows with the [pinned Rust toolchain](rust-toolchain.toml).
A pull request checks what it changes, the command, Axio Desktop or
both, on Linux and Windows. Risky changes and code for the Mac are also
checked on macOS before the merge, and everything is checked on all
three after it. Documentation-only changes get a shorter Linux check. [Release rehearsal and the alpha
release](docs/alpha.md) require the command and Axio Desktop to pass on
all three platforms.
The [development setup](CONTRIBUTING.md#development-setup) covers
prerequisites, the optional `just` helpers, local checks, worktrees and
T3 Code.

Contributions are welcome. Start with a [bug report](https://github.com/umbral-au/axio/issues/new/choose),
a documentation improvement or a small fix. For larger changes, discuss
the idea in an issue first. See [Contributing](CONTRIBUTING.md) for how
we review and merge changes.

Please report sensitive issues [privately](SECURITY.md).

## Licence

[Apache License 2.0](LICENSE). From 0.1.0-alpha.2, each download has a
`THIRD-PARTY-NOTICES.txt` with the licences of the open-source software
inside it.

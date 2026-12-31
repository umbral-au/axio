import shlex
import sys
from voice_trials import app, run_trial, verify

ORDER = 20
UNIX_ONLY = True


# Other agents, played by made-up programs. The search path holds only these.
def run(ctx):
    cove, state, programs = ctx.root / "agent-cove", ctx.root / "agent-cove-data", ctx.root / "made-up/bin"
    for folder in [cove, state, programs.parent, programs]:
        folder.mkdir(mode=0o700)
    # The new terminal has its own login files. Before pressing Return
    # the trial waits for proof that only the made-up programs can run.
    startup = (f"export PATH={shlex.quote(str(programs))}\n"
               'export HISTFILE=/dev/null\n'
               'PS1="reef> "\n'
               ': > "$PATH/../shell-ready"\n')
    for name in [".bash_profile", ".zshrc", ".zlogin"]:
        (state / name).write_text(startup)
    for name, version, signed_in in [
            ("claude", "9.8.7 (Claude Code)", """if [ -e "$here/../changed-plan" ]; then
  echo '{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max"}'
else
  echo '{"loggedIn": true, "authMethod": "claude.ai"}'
fi"""),
            ("codex", "codex-cli 9.8.7", "[ -e \"$here/../signed-in\" ] && echo Logged in using ChatGPT || { echo Not logged in >&2; exit 1; }")]:
        program = programs / name
        program.write_text(f"""#!/bin/sh
here=${{0%/*}}
echo "{name} $*" >> "$here/../asked"
if [ "$1" = "--version" ] && [ -e "$here/../wait" ]; then
    : > "$here/../waiting"
    while [ -e "$here/../wait" ]; do /bin/sleep 0.05; done
fi
case "$1" in
--version) echo "{version}";;
*) {signed_in};;
esac
""")
        program.chmod(0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", cove, "--test-agent-choice"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), AXIO_DIR=str(state), AXIO_TRIAL_AGENTS=str(programs)),
                    timeout=90)
    verify(run)
    if b"Agent choice passed." not in run.stdout:
        sys.exit("The trial of choosing an agent did not finish.")

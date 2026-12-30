# Pull requests

This acceptance point belongs to [AUT-037](README.md).

- **74.** Push the branch of a project and open its pull request through the
      person's own signed-in `gh`, after a review of what leaves the
      computer and where it goes. Refuse a remote whose addresses for
      reading and pushing name different repositories. Check commit,
      addresses, hook, account and what GitHub says about the repository
      again and push the branch up to that commit.
      Count as new what neither the branch nor the main branch has there
      now. Report pushing and opening as two results. Never force, delete
      or push tags. Never open two for one branch. Show the state, the
      checks with their commit and what stands in the way. Open only the
      page of that pull request and pages of its repository. Ask GitHub
      nothing before the first click in a project, and unasked at most
      once a minute after it. End open questions with their project. Never
      read the token.
- **Verification for 74.** [Pull request tests](../../../crates/axio-git/src/changes/pull_request/tests.rs)
  and [those of the question](../../../apps/desktop/src/changes/pull_request/question/tests.rs)
  use a made-up `gh` and a bare repository. They cover signing out half
  way, strange and endless answers, different addresses for reading and
  pushing, a remote that moved, an account or repository that is another
  one after the review, a stop before and after a push arrived,
  and a pull request that was opened although `gh` failed. They run on
  macOS and Linux. The tests of [addresses](../../../crates/axio-git/src/changes/pull_request/remote.rs),
  [hooks](../../../crates/axio-git/src/changes/pull_request/hook.rs) and
  [late answers](../../../apps/desktop/src/changes/pull_request/control.rs) run on
  Windows as well. [Pace tests](../../../apps/desktop/src/changes/pull_request/pace.rs)
  use a made-up clock. The [window trial](../../../apps/desktop/tests/window/pull_requests.rs)
  opens one, pushes another commit, reads a failed check and closes the
  project during a look. Nothing has been tried against GitHub itself yet,
  and no push has been tried on Windows.

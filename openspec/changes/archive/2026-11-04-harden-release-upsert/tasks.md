## 1. Implementation

- [x] 1.1 Set `tag_name` and `name` in the reset of a draft in `publish.sh`.
- [x] 1.2 Check for a published release before the count of the matches.
- [x] 1.3 Handle `--version` and `-V` before the current directory, with `writeln!`. Correct the usage text.
- [x] 1.4 Add the tests 13 to 16 to `test-publish.sh` and the test for a deleted directory to `version.rs`.
- [x] 1.5 Run the mutation checks: test 13 and test 14 fail when their guard is removed.
- [x] 1.6 Widen the timing of `write_requested_before_the_deadline_completes_across_it` (deadline 3 s, pause 4.5 s). With the old 1 s deadline the worker of a debug build sometimes sent its request after the deadline, and the test failed about 1 run in 3. With the new values it passed 8 runs in 8.

## 2. Merge

- [x] 2.1 Run the gates: the publish tests, shellcheck (local 0.11; Docker was down for 0.9.0), fmt, clippy, and the workspace tests. The Sonnet re-check found no blocker and no major finding. Its three minor findings are in: a spec scenario, a usage-text assertion, and a closed-stdout test.
- [x] 2.2 Merge into `main`. The CI run decides: a red run gets a fix in a new commit.
- [x] 2.3 Archive this change.
- Open: `tag_name` in the PATCH of a real draft is checked only against the fake server. The next real release run confirms it.

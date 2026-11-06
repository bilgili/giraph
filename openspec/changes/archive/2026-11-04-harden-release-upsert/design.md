## Context

The script `publish.sh` owns the choice of the release for a tag (guard G3 of the change `add-release-packaging`). The function `build::engine()` owns the version line (change `add-version-flag`, D1). This change keeps both owners and closes the gaps that the review found.

## Decisions

**D1. The reset restores the invariant that the selection relies on.** The selection accepts a draft by its release name. The reset therefore writes `tag_name` and `name` to the tag in the same call that writes the notes. After the reset, the draft that G2 checked and the release that a person publishes have the same tag. The discarded alternative is to reject a draft whose real tag name differs. That rejection stops a run for a case that the script can repair, and it adds a new failure mode for the person who publishes.

**D2. A published release ends the run before the count.** The script counts the matches after it has checked that none is published. A published release next to a draft of the same name then gives the message "already published". The behaviour does not change: no write happens in both cases. The discarded alternative is a new message for the pair. One message for one cause is simpler.

**D3. The version flag runs before the working directory.** The flag does not need the directory. The check moves to the top of `main`, so a deleted directory cannot make it panic. The output uses `writeln!` and ignores the error, so a closed pipe does not panic.

**D4. The root cause stays as observed.** The review asked whether GitHub reports `untagged-<hash>` as the tag name of a draft in the list endpoint. The real run for `v0.1.0` showed it: the list returned `tag_name: untagged-76f8ef1bb2bccda0a986` for the draft, and `name: v0.1.0`. The selection accepts both a tag name and a release name for a draft, so it is correct if GitHub reports either.

## Review and model

No TLA+ model: the change adds no state and no new interleaving. The guards G2, G3, and G5 keep their order, and the model `design.tla` of `add-release-packaging` still describes them. The review of the earlier changes was done by an Opus subagent. This change is covered by the mutation checks below.

## Verification

Each new test fails when its guard is removed (mutation check): test 13 without the tag in the reset, test 14 without `.draft` in the selector.

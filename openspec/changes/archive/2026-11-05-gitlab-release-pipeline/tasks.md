## 1. Design

- [x] 1.1 Extend the TLA+ model with two remotes and one publisher, and check it with TLC (design D9).

## 2. Repository

- [x] 2.1 Write `.gitlab-ci.yml` (design D3, D4, D5, D6, D7).
- [x] 2.2 Remove the `push` trigger of `.github/workflows/release.yml` (design D2).
- [x] 2.3 Update `docs/release.md` (design D8).

## 3. Infrastructure

- [x] 3.1 Create `root/giraph` and `root/giraph-grammars`, protect the tags `v*`, add `root/giraph` to the job token allowlist of `root/giraph-grammars`, and set the pipeline variable role to no one (design D1, D6, D7).
- [x] 3.2 Add the `gitlab` remotes and push `main` (design D1).
- [x] 3.3 Register and start the Mac runner (design D5).
- [x] 3.4 The owner creates the GitHub token, writes it into Infisical, and creates the giraph machine identity (design D6).

## 4. Verification

- [x] 4.1 Run a web pipeline on `main` as the dry run.
- [x] 4.2 Bump to 0.13.0, run the tag pipeline of `v0.13.0`, and check the draft (design D2).

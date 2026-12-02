# CI and releases

The GitHub workflows that check CEbox, publish its releases and deploy this site. They live in `.github/workflows`. Every third-party action is pinned to a full commit SHA, and every job checks out the code with `persist-credentials: false` and read-only permissions unless it needs more.

| Workflow | File | Runs on |
| --- | --- | --- |
| [CI](#ci) | `ci.yml` | Pushes to `main`, pull requests, merge queues, by hand, and from the release workflow |
| [Fuzz](#fuzz) | `fuzz.yml` | Every night, pull requests that change `fuzz/**`, by hand |
| [Scheduled checks](#scheduled-checks) | `audit.yml` | Every day, by hand |
| [CodeQL](#codeql) | `codeql.yml` | Pushes to `main`, pull requests, every Monday, by hand |
| [Release](#release) | `release.yml` | Pushing a `v*` tag, by hand |
| [Docs](#docs) | `docs.yml` | Pushes to `main` and pull requests that change the docs, by hand |

## Pinned versions

`.github/ci-versions.env` pins every tool version CI uses, in one place:

| Variable | Used for |
| --- | --- |
| `RUST_VERSION` | The stable toolchain for builds, tests and releases |
| `RUST_NIGHTLY` | The dated nightly toolchain for fuzzing |
| `CARGO_DENY_VERSION` | `cargo deny` |
| `CARGO_FUZZ_VERSION` | `cargo fuzz` |
| `CARGO_LLVM_COV_VERSION` | Coverage |
| `ACTIONLINT_VERSION` | Workflow linting |
| `FUZZ_SECONDS` | Seconds per target in the nightly fuzz run |
| `FUZZ_SMOKE_SECONDS` | Seconds per target when a pull request changes the fuzz targets |
| `ZENSICAL_VERSION` | The documentation site generator |

The local composite action `.github/actions/setup` loads this file into the environment, installs the pinned stable or nightly toolchain with the requested components and targets, installs the Linux packages the desktop app links against when asked, and sets up the cargo cache. The cache is only saved from `main`.

## CI

`ci.yml` is the main check. Its last job, **CI result**, passes only when every other job passed or was skipped, so it sums up the whole workflow in one check.

| Job | What it checks |
| --- | --- |
| Lint | `cargo fmt --check` and `cargo clippy -- -D warnings` on the main and the fuzz workspaces. The project rules: no em or en dashes in any tracked file, no comments in Rust files, no committed `.rom` or `.cebox` files. `actionlint` on the workflows, downloaded and checked against its published checksums |
| Test | Builds and runs the unit tests on Linux x86_64 and arm64 (the whole workspace) and on Windows (`cebox-core`, `cebox` and `lockstep`). Then a smoke test: `cebox --version` must work and `cebox test` with a missing ROM must exit with code 2 |
| Coverage | `cargo llvm-cov` over `cebox-core` and `cebox`. The total and a per-file table go to the job summary, and `lcov.info` is uploaded as the `coverage` artifact |
| Dependencies and licenses | `cargo deny check` (advisories, licenses, bans, sources) on the main workspace, and advisories, bans and sources on the fuzz workspace. Rules are in `deny.toml` |
| Fuzz targets build | Builds every fuzz target with AddressSanitizer and runs each on its seeds. See [Fuzzing](fuzzing.md) |
| Lua tests on a real ROM | Builds `cebox`, downloads the encrypted ROM, decrypts it with the `CE_ROM_KEY` secret and runs `cebox test examples/tests` with JUnit, JSON and failure artifacts. The ROM is shredded afterwards; on failure the artifacts are uploaded as `cebox-artifacts` |

macOS is not in this workflow, because hosted macOS runners often queue for a long time. It runs in the [scheduled checks](#scheduled-checks) instead.

### The CE_ROM_KEY secret

The real ROM job needs a ROM, which cannot be in a public repository. The workflow downloads a `gpg --symmetric` encrypted ROM from the URL in `CE_ROM_URL` and decrypts it with the repository secret `CE_ROM_KEY`:

- The decrypted ROM goes to `RUNNER_TEMP` with `umask 077`, and the passphrase reaches `gpg` on standard input.
- After the tests, the ROM is removed with `shred -u` (or `rm` when `shred` is missing), even when the tests failed.
- Without the secret, for example in a fork, the job prints a notice and skips its steps instead of failing.
- On pull requests from forks the job does not run at all, so fork code never sees the key.

To run the job in your own fork, upload your own encrypted ROM, change `CE_ROM_URL` in `ci.yml`, and add the passphrase as `CE_ROM_KEY`. See [Supplying the ROM](../action/rom.md) for the encryption command.

## Fuzz

`fuzz.yml` runs every fuzz target for `FUZZ_SECONDS` each night at 03:17 UTC, with the corpus kept in the Actions cache between nights. Crash inputs are uploaded as `fuzz-crash-<target>`. See [Fuzzing](fuzzing.md#in-ci).

## Scheduled checks

`audit.yml` runs every day at 06:05 UTC:

| Job | What it checks |
| --- | --- |
| Security advisories | `cargo deny check advisories` on both lock files against the RustSec database, so a new advisory shows up even without a commit |
| Rust stable and Rust beta | Clippy and the tests with the newest stable and beta releases, to catch breakage before the pinned version moves |
| Test (macOS) | The unit tests of `cebox-core`, `cebox` and `lockstep` on macOS |

## CodeQL

`codeql.yml` runs GitHub's CodeQL with the `security-and-quality` queries on the Rust code and on the workflows themselves. Findings appear in the repository's security tab.

## Release

Pushing a tag that starts with `v` publishes a release. You can also run the workflow by hand with an existing tag.

1. **CI.** The whole [CI workflow](#ci) runs first. A failure stops the release.
2. **Build.** One job per target:

    | Target | Runner | Contents |
    | --- | --- | --- |
    | `x86_64-unknown-linux-gnu` | Ubuntu 22.04 | `cebox`, `cebox-gui` |
    | `aarch64-unknown-linux-gnu` | Ubuntu 22.04 arm | `cebox`, `cebox-gui` |
    | `aarch64-apple-darwin` | macOS | `cebox` |
    | `x86_64-apple-darwin` | macOS | `cebox` |
    | `x86_64-pc-windows-msvc` | Windows | `cebox.exe` |

    Each archive also holds `README.md`, `LICENSE` and the `docs` folder. Linux and macOS archives are `cebox-<target>.tar.gz`, the Windows one is `cebox-<target>.zip`, each with one top folder `cebox-<target>`. Every binary except the `x86_64-apple-darwin` one is run with `--version` as a check.

3. **Publish.**
    - Writes `SHA256SUMS` with the SHA-256 of every archive, and shows it in the job summary.
    - Creates build provenance attestations for the archives.
    - Creates the GitHub release `CEbox <tag>` with generated notes, or adds the files to it when it already exists. A tag with a `-`, such as `v0.3.0-rc.1`, becomes a prerelease.

The desktop app is only in the Linux archives.

### Verifying a download

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify cebox-x86_64-unknown-linux-gnu.tar.gz --repo alessiodam/CEbox
```

The [GitHub Action](../action/index.md) checks `SHA256SUMS` on every install.

## Docs

`docs.yml` builds this site:

1. Installs Python and `zensical` at `ZENSICAL_VERSION`.
2. Runs `zensical build --clean --strict`, so a broken link or another warning fails the build.
3. Runs `tools/docs/llms.py site`, which adds `llms.txt` and the Markdown sources of every page to the site for AI agents.
4. On pushes to `main` and manual runs, uploads the site and deploys it to GitHub Pages. `docs/CNAME` serves it at [cebox.alessiodam.dev](https://cebox.alessiodam.dev).

Pull requests only build, so they catch broken pages without deploying. See [Building this documentation](index.md#building-this-documentation) to build it locally.

## Dependabot

`.github/dependabot.yml` checks for updates every week:

| Ecosystem | Where | Grouped as |
| --- | --- | --- |
| Cargo | `/` and `/fuzz` | One `cargo` pull request |
| GitHub Actions | `/` | One `actions` pull request |

Commits use the `chore` prefix, matching the project's Conventional Commits.

# Outputs and reports

The action reports results in four places: step outputs for later steps, a job summary, annotations on failing test lines, and an uploaded artifact.

## Step outputs

Give the action step an `id` to read them:

```yaml
- uses: alessiodam/CEbox-action@v0
  id: cebox
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}

- if: always()
  run: echo "${{ steps.cebox.outputs.passed }} of ${{ steps.cebox.outputs.total }} passed"
```

| Output | Meaning |
| --- | --- |
| `outcome` | `passed` (exit code 0), `failed` (exit code 1), `error` (any other exit code, a configuration problem) or `skipped` (`run-tests` is `false`) |
| `exit-code` | Exit code of `cebox test`: 0, 1 or 2. Empty when tests did not run. A run killed by a signal reports 128 |
| `total` | Number of tests |
| `passed` | Tests that passed |
| `failed` | Tests with a failed assertion |
| `errors` | Tests that errored or timed out |
| `skipped` | Skipped tests |
| `duration-ms` | Wall time of the run in milliseconds |
| `report-json` | Absolute path of `report.json` |
| `report-junit` | Absolute path of `junit.xml` |
| `artifacts-dir` | Absolute path of the failure artifacts folder |
| `artifact-url` | URL of the uploaded artifact. Empty when nothing was uploaded |
| `session-output` | Absolute path of `session.jsonl`, the session answers |
| `cebox-path` | Absolute path of the `cebox` binary |
| `cebox-version` | Version printed by `cebox --version`, without the `cebox` prefix |

The counts come from `report.json`. When there is no report, for example because `cebox test` stopped on a configuration error, they are `0`. `outcome` and the counts are set by the report step, which only runs when the test step itself succeeded (it succeeds even when tests fail, as it only records the exit code).

The exit codes of `cebox test` are described in [Running CEbox in CI](../ci.md#exit-codes).

## Job summary

With `summary: true` (the default) the action appends Markdown to the job summary:

- A heading `CEbox tests: <outcome>`, or `CEbox tests, shard 2/4: <outcome>` for a shard.
- A table with total, passed, failed, errors, skipped and the wall time in seconds.
- One collapsed section per failing or erroring test, titled `<status> <file> > <test name>`, with the location, the failure message, the artifact paths relative to `working-directory` and the test's output.
- When more than one test has a duration, a collapsed **Slowest tests** table with the five slowest tests, their wall time and emulated frames.
- When a session script ran, the number of requests, how many failed, how many screenshots were saved, and one line per failed request with its `id` and error.
- The CEbox version in small print.

When `cebox test` exited without writing a report, the summary says so and points to the step log. No summary is written when there was nothing to report.

## Annotations

With `annotations: true` (the default) each failing or erroring test becomes an error annotation:

- **File and line** come from the test's `location` in the report (`file:line`), made relative to the workspace, so GitHub shows the annotation on that line in the pull request diff. Without a location, the test file is used.
- **Title** is `CEbox failure: <test name>` for a failed assertion and `CEbox error: <test name>` for an error or timeout.
- **Message** is the failure message, cut to 4000 characters.

At most 50 tests are annotated per run.

The action also prints its own errors as annotations titled `CEbox action`, for example `tests failed`, `cebox test exited with code 2, a configuration problem` or `3 session requests failed`.

## Artifact

The upload step uploads two folders, `artifacts-dir` and `report-dir`, as one artifact.

### When it uploads

| `upload-artifacts` | Uploads when |
| --- | --- |
| `on-failure` (default) | The exit code of `cebox test` is not `0`, a session request failed, or the report step failed |
| `always` | Every run |
| `never` | Never |

Nothing is uploaded when the test step itself failed, for example on an invalid `shard`. Empty folders upload nothing, and the step does not fail when there are no files.

!!! note
    With `run-tests: false` the exit code is empty, which `on-failure` treats as not `0`. Whatever is in the report folder (for example session answers) is uploaded.

### Name

The artifact is called `artifact-name` (default `cebox-results`). With a `shard`, the action appends `-INDEX-of-COUNT`, so each shard of a matrix gets its own artifact:

| `shard` | Artifact |
| --- | --- |
| | `cebox-results` |
| `1/4` | `cebox-results-1-of-4` |
| `2/4` | `cebox-results-2-of-4` |

An existing artifact with the same name in the run is overwritten. `artifact-retention-days` sets how long it is kept, `0` for the repository default.

### Contents

From `report-dir` (default `cebox-report`):

| File | What it is |
| --- | --- |
| `report.json` | The JSON report of `cebox test`. See [Reports](../testing/reports.md) |
| `junit.xml` | The JUnit XML report |
| `service.log` | Output of the `service` command, when there is one |
| `session.jsonl` | Every answer of the session script, one per line |
| `session-<id>.png` | Each screenshot in a session answer. The `id` keeps only letters, digits, `_`, `.` and `-`, other characters become `_` |
| `session-summary.json` | Number of requests, the failed ones with their errors, the saved images and the exit code of `cebox serve` |

From `artifacts-dir` (default `cebox-artifacts`), one folder per failing test, `<file>/<test>/`:

| File | What it is |
| --- | --- |
| `screenshot.png` | The screen at the moment of failure |
| `state.cebox` | The full machine state at the moment of failure |
| `trace.txt` | The failure message, registers, frame and cycle counters, call stack, stack words, the last 256 instructions, the next instruction, console output, logpoint messages and the Lua output |

File and test names are made safe for every file system: characters other than letters, digits, `-` and `.` become `_`, and names are cut to 80 characters. Tests that compare the screen with a reference PNG also write `actual.png` and `diff.png` on a mismatch.

## Replaying a failure

Runs are deterministic. The same ROM, test and CEbox version fail the same way on your machine.

1. Download the artifact from the run page, or with the GitHub CLI:

    ```sh
    gh run download RUN_ID --name cebox-results
    ```

2. Read `trace.txt` for the registers, the call stack and the last instructions.
3. Open `state.cebox` in the desktop app to continue in the debugger from the exact moment of failure:

    ```sh
    cebox-gui state.cebox
    ```

4. Or open it headless in `cebox serve` or `cebox mcp`, for yourself or an AI agent:

    ```json
    {"command": "open", "arguments": {"state": "state.cebox"}}
    ```

5. Or run the test again locally with the same CEbox version:

    ```sh
    cebox test tests --rom rom.rom --filter "adds two numbers"
    ```

`cebox-version` in the outputs and the summary footer tell you which version to use. See [Agents](../agents.md) for investigating a state with an agent.

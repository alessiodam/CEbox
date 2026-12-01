use std::{
    env,
    io::{IsTerminal, Write},
    time::Duration,
};

use crate::testing::report::{Status, Summary, TestResult};

const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";
const DETAIL_INDENT: &str = "        ";

pub struct Painter {
    enabled: bool,
}

impl Painter {
    pub fn for_stdout() -> Painter {
        Painter {
            enabled: std::io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none(),
        }
    }

    fn paint(&self, color: &str, text: &str) -> String {
        if self.enabled {
            format!("{color}{text}{RESET}")
        } else {
            text.to_string()
        }
    }
}

fn label(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Pass => ("PASS ", GREEN),
        Status::Fail => ("FAIL ", RED),
        Status::Error => ("ERROR", RED),
        Status::Skipped => ("SKIP ", YELLOW),
    }
}

pub fn file_block(painter: &Painter, file: &str, results: &[TestResult]) -> String {
    let mut text = format!("{}\n", painter.paint(BOLD, file));
    for result in results {
        let (word, color) = label(result.status);
        let timing = if result.status == Status::Skipped {
            String::new()
        } else {
            format!(" ({} ms)", result.duration_ms)
        };
        text.push_str(&format!(
            "  {}  {}{}\n",
            painter.paint(color, word),
            result.name,
            painter.paint(DIM, &timing)
        ));
        if let Some(location) = &result.location {
            text.push_str(&format!(
                "{DETAIL_INDENT}{}\n",
                painter.paint(DIM, location)
            ));
        }
        if let Some(message) = &result.message {
            for line in message.lines() {
                text.push_str(&format!("{DETAIL_INDENT}{}\n", painter.paint(color, line)));
            }
        }
        for artifact in &result.artifacts {
            text.push_str(&format!(
                "{DETAIL_INDENT}{}\n",
                painter.paint(DIM, &format!("saved {artifact}"))
            ));
        }
        if result.status != Status::Pass && !result.output.is_empty() {
            text.push_str(&format!("{DETAIL_INDENT}output:\n"));
            for line in result.output.lines() {
                text.push_str(&format!("{DETAIL_INDENT}  {line}\n"));
            }
        }
    }
    text
}

pub fn summary_line(painter: &Painter, results: &[TestResult], elapsed: Duration) -> String {
    let summary = Summary::of(results);
    let color = if summary.succeeded() { GREEN } else { RED };
    let counts = format!(
        "{} passed, {} failed, {} errors, {} skipped",
        summary.passed, summary.failed, summary.errors, summary.skipped
    );
    format!(
        "\n{} ({} tests) in {:.2} s\n",
        painter.paint(color, &counts),
        summary.total(),
        elapsed.as_secs_f64()
    )
}

pub fn print(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_show_location_message_and_artifacts() {
        let failed = TestResult {
            file: "a.test.lua".to_string(),
            name: "adds".to_string(),
            status: Status::Fail,
            duration_ms: 12,
            message: Some("expected 4 but got 5".to_string()),
            location: Some("a.test.lua:7".to_string()),
            artifacts: vec!["out/screenshot.png".to_string()],
            frames: 0,
            cycles: 0,
            output: "hello".to_string(),
        };
        let painter = Painter { enabled: false };
        let text = file_block(&painter, "a.test.lua", std::slice::from_ref(&failed));
        assert_eq!(
            text,
            "a.test.lua\n  FAIL   adds (12 ms)\n        a.test.lua:7\n        expected 4 but got 5\n        saved out/screenshot.png\n        output:\n          hello\n"
        );
        assert!(
            summary_line(&painter, &[failed], Duration::from_secs(1))
                .contains("0 passed, 1 failed, 0 errors, 0 skipped (1 tests)")
        );
    }
}

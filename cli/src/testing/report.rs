use std::time::Duration;

use serde_json::{Value, json};

const MILLISECONDS_PER_SECOND: f64 = 1000.0;
const FIRST_PRINTABLE: u32 = 0x20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    Error,
    Skipped,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Error => "error",
            Status::Skipped => "skipped",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TestResult {
    pub file: String,
    pub name: String,
    pub status: Status,
    pub duration_ms: u64,
    pub message: Option<String>,
    pub location: Option<String>,
    pub artifacts: Vec<String>,
    pub frames: u64,
    pub cycles: u64,
    pub output: String,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Summary {
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub skipped: usize,
}

impl Summary {
    pub fn of<'a>(results: impl IntoIterator<Item = &'a TestResult>) -> Summary {
        let mut summary = Summary::default();
        for result in results {
            match result.status {
                Status::Pass => summary.passed += 1,
                Status::Fail => summary.failed += 1,
                Status::Error => summary.errors += 1,
                Status::Skipped => summary.skipped += 1,
            }
        }
        summary
    }

    pub fn succeeded(&self) -> bool {
        self.failed == 0 && self.errors == 0
    }

    pub fn total(&self) -> usize {
        self.passed + self.failed + self.errors + self.skipped
    }
}

pub fn json_report(results: &[TestResult], elapsed: Duration) -> Value {
    let summary = Summary::of(results);
    let tests: Vec<Value> = results
        .iter()
        .map(|result| {
            json!({
                "file": result.file,
                "name": result.name,
                "status": result.status.name(),
                "duration_ms": result.duration_ms,
                "message": result.message,
                "location": result.location,
                "artifacts": result.artifacts,
                "frames": result.frames,
                "cycles": result.cycles,
                "output": result.output,
            })
        })
        .collect();
    json!({
        "summary": {
            "total": summary.total(),
            "passed": summary.passed,
            "failed": summary.failed,
            "errors": summary.errors,
            "skipped": summary.skipped,
            "duration_ms": elapsed.as_millis() as u64,
        },
        "tests": tests,
    })
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\t' | '\n' | '\r' => escaped.push(character),
            control
                if (control as u32) < FIRST_PRINTABLE
                    || control == '\u{FFFE}'
                    || control == '\u{FFFF}' =>
            {
                escaped.push('?');
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn seconds(milliseconds: u64) -> String {
    format!("{:.3}", milliseconds as f64 / MILLISECONDS_PER_SECOND)
}

pub fn junit_report(results: &[TestResult], elapsed: Duration) -> String {
    let summary = Summary::of(results);
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<testsuites name=\"cebox\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\" time=\"{}\">\n",
        summary.total(),
        summary.failed,
        summary.errors,
        summary.skipped,
        seconds(elapsed.as_millis() as u64)
    ));
    let mut files: Vec<&str> = Vec::new();
    for result in results {
        if !files.contains(&result.file.as_str()) {
            files.push(&result.file);
        }
    }
    for file in files {
        let suite: Vec<&TestResult> = results
            .iter()
            .filter(|result| result.file == file)
            .collect();
        let counts = Summary::of(suite.iter().copied());
        let time: u64 = suite.iter().map(|result| result.duration_ms).sum();
        xml.push_str(&format!(
            "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\" time=\"{}\">\n",
            escape(file),
            counts.total(),
            counts.failed,
            counts.errors,
            counts.skipped,
            seconds(time)
        ));
        for result in suite {
            xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}\" time=\"{}\">\n",
                escape(file),
                escape(&result.name),
                seconds(result.duration_ms)
            ));
            let message = result.message.as_deref().unwrap_or_default();
            let mut details = message.to_string();
            if let Some(location) = &result.location {
                details = format!("{location}: {details}");
            }
            for artifact in &result.artifacts {
                details.push_str(&format!("\nartifact: {artifact}"));
            }
            match result.status {
                Status::Fail => xml.push_str(&format!(
                    "      <failure message=\"{}\">{}</failure>\n",
                    escape(message),
                    escape(&details)
                )),
                Status::Error => xml.push_str(&format!(
                    "      <error message=\"{}\">{}</error>\n",
                    escape(message),
                    escape(&details)
                )),
                Status::Skipped => xml.push_str("      <skipped/>\n"),
                Status::Pass => {}
            }
            if !result.output.is_empty() {
                xml.push_str(&format!(
                    "      <system-out>{}</system-out>\n",
                    escape(&result.output)
                ));
            }
            xml.push_str("    </testcase>\n");
        }
        xml.push_str("  </testsuite>\n");
    }
    xml.push_str("</testsuites>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(name: &str, status: Status, message: Option<&str>) -> TestResult {
        TestResult {
            file: "a.test.lua".to_string(),
            name: name.to_string(),
            status,
            duration_ms: 1500,
            message: message.map(str::to_string),
            location: message.map(|_| "a.test.lua:3".to_string()),
            artifacts: Vec::new(),
            frames: 10,
            cycles: 20,
            output: String::new(),
        }
    }

    fn sample() -> Vec<TestResult> {
        vec![
            result("adds", Status::Pass, None),
            result(
                "<compares> & \"quotes\"",
                Status::Fail,
                Some("expected 4 but got 5"),
            ),
            result("skips", Status::Skipped, None),
        ]
    }

    #[test]
    fn json_report_has_every_field() {
        let report = json_report(&sample(), Duration::from_millis(2000));
        assert_eq!(report["summary"]["failed"], 1);
        assert_eq!(report["summary"]["total"], 3);
        assert_eq!(report["tests"][1]["status"], "fail");
        assert_eq!(report["tests"][1]["message"], "expected 4 but got 5");
        assert_eq!(report["tests"][1]["location"], "a.test.lua:3");
        assert_eq!(report["tests"][0]["duration_ms"], 1500);
        assert_eq!(report["tests"][0]["frames"], 10);
    }

    #[test]
    fn junit_report_escapes_and_counts() {
        let xml = junit_report(&sample(), Duration::from_millis(2000));
        assert!(
            xml.contains("tests=\"3\" failures=\"1\" errors=\"0\" skipped=\"1\" time=\"2.000\"")
        );
        assert!(xml.contains("name=\"&lt;compares&gt; &amp; &quot;quotes&quot;\""));
        assert!(xml.contains(
            "<failure message=\"expected 4 but got 5\">a.test.lua:3: expected 4 but got 5</failure>"
        ));
        assert!(xml.contains("<skipped/>"));
        assert_eq!(escape("a\u{1}b"), "a?b");
    }
}

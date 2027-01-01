use std::fmt::Write;

use crate::{
    calc::Calc,
    debug::expression::{Context, Expression, ExpressionError},
    disassembler::Symbols,
};

const OPEN: char = '{';
const CLOSE: char = '}';
const HEX_SUFFIX: &str = ":x";
const MAX_PARTS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Decimal(Expression),
    Hex(Expression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    text: String,
    parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub breakpoint: u32,
    pub arm: bool,
    pub pc: u32,
    pub cycles: u64,
    pub text: String,
}

impl Template {
    pub fn parse(text: &str, symbols: &Symbols) -> Result<Template, ExpressionError> {
        let mut parts = Vec::new();
        let mut rest = text;
        let mut offset = 0;
        while let Some(start) = rest.find(OPEN) {
            if parts.len() >= MAX_PARTS {
                return Err(ExpressionError {
                    position: offset,
                    message: format!("a log message holds at most {MAX_PARTS} parts"),
                });
            }
            if start > 0 {
                parts.push(Part::Text(rest[..start].to_string()));
            }
            let Some(length) = rest[start..].find(CLOSE) else {
                return Err(ExpressionError {
                    position: offset + start,
                    message: "'{' is never closed".to_string(),
                });
            };
            let inside = &rest[start + 1..start + length];
            let (source, hex) = match inside.strip_suffix(HEX_SUFFIX) {
                Some(source) => (source, true),
                None => (inside, false),
            };
            let expression =
                Expression::parse(source, symbols).map_err(|error| ExpressionError {
                    position: offset + start + 1 + error.position,
                    message: error.message,
                })?;
            parts.push(if hex {
                Part::Hex(expression)
            } else {
                Part::Decimal(expression)
            });
            offset += start + length + 1;
            rest = &rest[start + length + 1..];
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_string()));
        }
        Ok(Template {
            text: text.to_string(),
            parts,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn render(&self, calc: &Calc, context: Context) -> String {
        let mut output = String::new();
        for part in &self.parts {
            match part {
                Part::Text(text) => output.push_str(text),
                Part::Decimal(expression) => {
                    let _ = write!(output, "{}", expression.evaluate(calc, context));
                }
                Part::Hex(expression) => {
                    let _ = write!(output, "{:X}", expression.evaluate(calc, context));
                }
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_fill_in_values() {
        let mut calc = Calc::new(&[0xFF; 0x100]).unwrap();
        calc.cpu.a = 42;
        calc.cpu.index[0] = 0xD0_1234;
        let template = Template::parse("a={a} hl=${hl:x} hit {hits}", &Symbols::new()).unwrap();
        let context = Context {
            hits: 3,
            ..Context::default()
        };
        assert_eq!(template.render(&calc, context), "a=42 hl=$D01234 hit 3");
    }

    #[test]
    fn broken_templates_point_at_the_problem() {
        let symbols = Symbols::new();
        let error = Template::parse("x {a", &symbols).unwrap_err();
        assert_eq!(error.position, 2);
        let error = Template::parse("ok {zz}", &symbols).unwrap_err();
        assert_eq!(error.position, 4);
        assert!(Template::parse(&"{a}".repeat(40), &symbols).is_err());
    }
}

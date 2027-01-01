#![no_main]

use cebox_core::{
    Calc,
    debug::{Context, Expression, Template},
    disassembler::parse_include,
};
use libfuzzer_sys::fuzz_target;

const BLANK_ROM_SIZE: usize = 16;

thread_local! {
    static CALC: Calc = Calc::new(&[0; BLANK_ROM_SIZE]).expect("a blank rom loads");
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (include, rest) = text.split_once('\0').unwrap_or(("", text));
    let (expression, template) = rest.split_once('\n').unwrap_or((rest, rest));
    let symbols = parse_include(include);
    let context = Context {
        hits: data.len() as u64,
        value: data.first().copied().map_or(0, u32::from),
        address: data.len() as u32,
    };
    CALC.with(|calc| {
        if let Ok(parsed) = Expression::parse(expression, &symbols) {
            let _ = parsed.evaluate(calc, context);
            assert!(Expression::parse(parsed.text(), &symbols).is_ok());
        }
        if let Ok(parsed) = Template::parse(template, &symbols) {
            let _ = parsed.render(calc, context);
        }
    });
});

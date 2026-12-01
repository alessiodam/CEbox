const INDENT: &str = "  ";
const QUOTE: char = '"';
const STORE: char = '→';
const SEPARATOR: char = ':';
const OPENERS: [&str; 4] = ["Then", "For(", "While ", "Repeat "];
const MIDDLE: &str = "Else";
const CLOSER: &str = "End";

fn statements(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_string = false;
    let mut start = 0;
    for (index, character) in line.char_indices() {
        match character {
            QUOTE => in_string = !in_string,
            STORE => in_string = false,
            SEPARATOR if !in_string => {
                parts.push(&line[start..index]);
                start = index + SEPARATOR.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&line[start..]);
    parts
}

pub fn reformat(source: &str) -> Vec<(usize, String)> {
    let mut depth = 0usize;
    let mut lines = Vec::new();
    for (index, line) in source.lines().enumerate() {
        for statement in statements(line) {
            let statement = statement.trim();
            let middle = statement == MIDDLE;
            if middle || statement == CLOSER {
                depth = depth.saturating_sub(1);
            }
            lines.push((index, format!("{}{statement}", INDENT.repeat(depth))));
            if middle || OPENERS.iter().any(|opener| statement.starts_with(opener)) {
                depth += 1;
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_indented_and_colons_split_statements() {
        let source = "For(I,1,3\nIf I=2:Then\nDisp \"A:B\nElse:Disp I\nEnd\nEnd";
        let formatted = reformat(source);
        let lines: Vec<(usize, &str)> = formatted
            .iter()
            .map(|(line, text)| (*line, text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (0, "For(I,1,3"),
                (1, "  If I=2"),
                (1, "  Then"),
                (2, "    Disp \"A:B"),
                (3, "  Else"),
                (3, "    Disp I"),
                (4, "  End"),
                (5, "End"),
            ]
        );
    }

    #[test]
    fn store_ends_a_string_and_stray_ends_do_not_underflow() {
        let lines = reformat("\"X→Str1:End:End\nDisp 1");
        let texts: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts, ["\"X→Str1", "End", "End", "Disp 1"]);
    }
}

use crate::{
    basic::{
        detokenize,
        tokens::{
            EQUATION_PREFIX, GRAPH_DATABASE_PREFIX, LIST_PREFIX, MATRIX_PREFIX, PICTURE_PREFIX,
            STRING_PREFIX,
        },
    },
    tifile::Variable,
};

const IMAGE_PREFIX: u8 = 0x3C;
const THETA: u8 = 0x5B;
const BUILTIN_LISTS: u8 = 6;
const NUMBERED_VARIABLES: u8 = 10;

pub const TYPE_REAL: u8 = 0x00;
pub const TYPE_LIST: u8 = 0x01;
pub const TYPE_MATRIX: u8 = 0x02;
pub const TYPE_EQUATION: u8 = 0x03;
pub const TYPE_STRING: u8 = 0x04;
pub const TYPE_PROGRAM: u8 = 0x05;
pub const TYPE_PROTECTED_PROGRAM: u8 = 0x06;
pub const TYPE_PICTURE: u8 = 0x07;
pub const TYPE_GRAPH_DATABASE: u8 = 0x08;
pub const TYPE_NEW_EQUATION: u8 = 0x0B;
pub const TYPE_COMPLEX: u8 = 0x0C;
pub const TYPE_COMPLEX_LIST: u8 = 0x0D;
pub const TYPE_WINDOW: u8 = 0x0F;
pub const TYPE_ZOOM: u8 = 0x10;
pub const TYPE_TABLE: u8 = 0x11;
pub const TYPE_BACKUP: u8 = 0x13;
pub const TYPE_APPVAR: u8 = 0x15;
pub const TYPE_TEMPORARY_PROGRAM: u8 = 0x16;
pub const TYPE_GROUP: u8 = 0x17;
pub const TYPE_REAL_FRACTION: u8 = 0x18;
pub const TYPE_IMAGE: u8 = 0x1A;
pub const TYPE_COMPLEX_FRACTION: u8 = 0x1B;
pub const TYPE_REAL_RADICAL: u8 = 0x1C;
pub const TYPE_COMPLEX_RADICAL: u8 = 0x1D;
pub const TYPE_COMPLEX_PI: u8 = 0x1E;
pub const TYPE_COMPLEX_PI_FRACTION: u8 = 0x1F;
pub const TYPE_REAL_PI: u8 = 0x20;
pub const TYPE_REAL_PI_FRACTION: u8 = 0x21;
pub const TYPE_OPERATING_SYSTEM: u8 = 0x23;
pub const TYPE_APPLICATION: u8 = 0x24;

pub fn type_name(type_id: u8) -> &'static str {
    match type_id {
        TYPE_REAL => "real",
        TYPE_LIST => "list",
        TYPE_MATRIX => "matrix",
        TYPE_EQUATION | TYPE_NEW_EQUATION => "equation",
        TYPE_STRING => "string",
        TYPE_PROGRAM => "program",
        TYPE_PROTECTED_PROGRAM => "protected program",
        TYPE_PICTURE => "picture",
        TYPE_GRAPH_DATABASE => "gdb",
        TYPE_COMPLEX => "complex",
        TYPE_COMPLEX_LIST => "complex list",
        TYPE_WINDOW => "window",
        TYPE_ZOOM => "zoom",
        TYPE_TABLE => "table",
        TYPE_BACKUP => "backup",
        TYPE_APPVAR => "appvar",
        TYPE_TEMPORARY_PROGRAM => "temporary program",
        TYPE_GROUP => "group",
        TYPE_REAL_FRACTION => "real fraction",
        TYPE_IMAGE => "image",
        TYPE_COMPLEX_FRACTION => "complex fraction",
        TYPE_REAL_RADICAL => "real radical",
        TYPE_COMPLEX_RADICAL => "complex radical",
        TYPE_COMPLEX_PI => "complex pi",
        TYPE_COMPLEX_PI_FRACTION => "complex pi fraction",
        TYPE_REAL_PI => "real pi",
        TYPE_REAL_PI_FRACTION => "real pi fraction",
        TYPE_OPERATING_SYSTEM => "operating system",
        TYPE_APPLICATION => "application",
        _ => "unknown",
    }
}

pub fn file_extension(type_id: u8) -> &'static str {
    match type_id {
        TYPE_REAL
        | TYPE_REAL_FRACTION
        | TYPE_REAL_RADICAL
        | TYPE_REAL_PI
        | TYPE_REAL_PI_FRACTION => "8xn",
        TYPE_LIST | TYPE_COMPLEX_LIST => "8xl",
        TYPE_MATRIX => "8xm",
        TYPE_EQUATION | TYPE_NEW_EQUATION => "8xy",
        TYPE_STRING => "8xs",
        TYPE_PROGRAM | TYPE_PROTECTED_PROGRAM | TYPE_TEMPORARY_PROGRAM => "8xp",
        TYPE_PICTURE => "8ci",
        TYPE_GRAPH_DATABASE => "8xd",
        TYPE_COMPLEX
        | TYPE_COMPLEX_FRACTION
        | TYPE_COMPLEX_RADICAL
        | TYPE_COMPLEX_PI
        | TYPE_COMPLEX_PI_FRACTION => "8xc",
        TYPE_WINDOW => "8xw",
        TYPE_ZOOM => "8xz",
        TYPE_TABLE => "8xt",
        TYPE_BACKUP => "8xb",
        TYPE_APPVAR => "8xv",
        TYPE_IMAGE => "8ca",
        TYPE_OPERATING_SYSTEM => "8eu",
        TYPE_APPLICATION => "8ek",
        _ => "8xg",
    }
}

fn readable(name: &[u8]) -> String {
    name.iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| match byte {
            THETA => 'θ',
            _ if byte.is_ascii_graphic() => char::from(byte),
            _ => '?',
        })
        .collect()
}

pub fn display_name(variable: &Variable) -> String {
    let [first, second, ..] = variable.name;
    let token = || detokenize(&[first, second]);
    match variable.type_id {
        TYPE_LIST | TYPE_COMPLEX_LIST if first == LIST_PREFIX && second < BUILTIN_LISTS => token(),
        TYPE_LIST | TYPE_COMPLEX_LIST if first == LIST_PREFIX => {
            format!("∟{}", readable(variable.name.get(1..).unwrap_or_default()))
        }
        TYPE_MATRIX if first == MATRIX_PREFIX => token(),
        TYPE_STRING if first == STRING_PREFIX => token(),
        TYPE_PICTURE if first == PICTURE_PREFIX => token(),
        TYPE_GRAPH_DATABASE if first == GRAPH_DATABASE_PREFIX => token(),
        TYPE_EQUATION | TYPE_NEW_EQUATION if first == EQUATION_PREFIX => token(),
        TYPE_IMAGE if first == IMAGE_PREFIX && second < NUMBERED_VARIABLES => {
            format!("Image{}", (second + 1) % NUMBERED_VARIABLES)
        }
        _ => readable(&variable.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(type_id: u8, name: &[u8]) -> Variable {
        let mut field = [0; 8];
        field[..name.len()].copy_from_slice(name);
        Variable {
            type_id,
            name: field,
            version: 0,
            archived: false,
            data: Vec::new(),
        }
    }

    #[test]
    fn names_variables_like_the_calculator() {
        let cases: [(u8, &[u8], &str); 10] = [
            (TYPE_PROGRAM, &[b'A', THETA, b'1'], "Aθ1"),
            (TYPE_APPVAR, b"Save", "Save"),
            (TYPE_LIST, &[LIST_PREFIX, 0], "L₁"),
            (TYPE_LIST, &[LIST_PREFIX, b'H', b'I'], "∟HI"),
            (TYPE_MATRIX, &[MATRIX_PREFIX, 2], "[C]"),
            (TYPE_STRING, &[STRING_PREFIX, 9], "Str0"),
            (TYPE_PICTURE, &[PICTURE_PREFIX, 0], "Pic1"),
            (TYPE_IMAGE, &[IMAGE_PREFIX, 4], "Image5"),
            (TYPE_EQUATION, &[EQUATION_PREFIX, 0x10], "Y₁"),
            (TYPE_GRAPH_DATABASE, &[GRAPH_DATABASE_PREFIX, 1], "GDB2"),
        ];
        for (type_id, name, expected) in cases {
            assert_eq!(display_name(&variable(type_id, name)), expected);
        }
        assert_eq!(type_name(TYPE_APPVAR), "appvar");
        assert_eq!(file_extension(TYPE_PROTECTED_PROGRAM), "8xp");
        assert_eq!(file_extension(TYPE_GROUP), "8xg");
    }
}

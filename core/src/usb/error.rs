use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    Busy,
    Timeout,
    Reset,
    InvalidName,
    TooLarge,
    NotFound,
    Calculator(u16),
    UnexpectedPacket(u16),
    Malformed(&'static str),
}

impl fmt::Display for LinkError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LinkError::Busy => write!(
                formatter,
                "the usb port is busy: a transfer is running or a device is plugged in"
            ),
            LinkError::Timeout => write!(formatter, "the usb link transfer timed out"),
            LinkError::Reset => write!(
                formatter,
                "the calculator reset during the usb link transfer"
            ),
            LinkError::InvalidName => {
                write!(formatter, "the variable name is not valid for its type")
            }
            LinkError::TooLarge => write!(formatter, "the variable is too large to transfer"),
            LinkError::NotFound => write!(formatter, "the calculator did not return the variable"),
            LinkError::Calculator(code) => {
                write!(
                    formatter,
                    "the calculator refused the transfer with dusb error 0x{code:04X}"
                )
            }
            LinkError::UnexpectedPacket(kind) => {
                write!(
                    formatter,
                    "the calculator sent an unexpected dusb packet 0x{kind:04X}"
                )
            }
            LinkError::Malformed(what) => {
                write!(formatter, "the calculator sent a malformed {what}")
            }
        }
    }
}

impl std::error::Error for LinkError {}

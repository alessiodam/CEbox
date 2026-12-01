use std::collections::VecDeque;

use crate::{
    state::{Persist, Reader, StateError, Writer},
    tifile::Variable,
    usb::{
        dusb::{Header, RAW_HEADER_SIZE},
        error::LinkError,
        host::{Command, Host, LinkStatus, Phase, Stage, VariableInfo},
        names::NAME_SIZE,
    },
};

const BYTES_LIMIT: usize = 0x100_0000;
const COUNT_LIMIT: usize = 0x1_0000;
const PHASES: [Phase; 8] = [
    Phase::Detached,
    Phase::Powering,
    Phase::Resetting,
    Phase::Addressing,
    Phase::Configuring,
    Phase::Negotiating,
    Phase::Ready,
    Phase::Draining,
];
const STAGES: [Stage; 8] = [
    Stage::Ping,
    Stage::Request,
    Stage::Contents,
    Stage::Finish,
    Stage::OsBegin,
    Stage::OsHeader,
    Stage::OsData,
    Stage::OsEnd,
];
const ERROR_KINDS: u8 = 9;
const STATUS_KINDS: u8 = 4;
const COMMAND_KINDS: u8 = 4;

fn write_vec(writer: &mut Writer, bytes: &[u8]) {
    writer.usize(bytes.len());
    writer.bytes(bytes);
}

fn read_vec(reader: &mut Reader, what: &'static str) -> Result<Vec<u8>, StateError> {
    let mut bytes = vec![0; reader.usize(BYTES_LIMIT, what)?];
    reader.bytes_into(&mut bytes, what)?;
    Ok(bytes)
}

fn read_name(reader: &mut Reader) -> Result<[u8; NAME_SIZE], StateError> {
    let mut name = [0; NAME_SIZE];
    reader.bytes_into(&mut name, "usb variable name")?;
    Ok(name)
}

fn read_string(reader: &mut Reader) -> Result<String, StateError> {
    String::from_utf8(read_vec(reader, "usb name")?).map_err(|_| StateError::Invalid("usb name"))
}

fn write_error(writer: &mut Writer, error: &LinkError) {
    let (kind, code) = match error {
        LinkError::Busy => (0, 0),
        LinkError::Timeout => (1, 0),
        LinkError::Reset => (2, 0),
        LinkError::InvalidName => (3, 0),
        LinkError::TooLarge => (4, 0),
        LinkError::NotFound => (5, 0),
        LinkError::Calculator(code) => (6, *code),
        LinkError::UnexpectedPacket(kind) => (7, *kind),
        LinkError::Malformed(_) => (8, 0),
    };
    writer.u8(kind);
    writer.u16(code);
}

fn read_error(reader: &mut Reader) -> Result<LinkError, StateError> {
    let kind = reader.choice(ERROR_KINDS, "usb link error")?;
    let code = reader.u16()?;
    Ok(match kind {
        0 => LinkError::Busy,
        1 => LinkError::Timeout,
        2 => LinkError::Reset,
        3 => LinkError::InvalidName,
        4 => LinkError::TooLarge,
        5 => LinkError::NotFound,
        6 => LinkError::Calculator(code),
        7 => LinkError::UnexpectedPacket(code),
        _ => LinkError::Malformed("packet"),
    })
}

fn write_variable(writer: &mut Writer, variable: &Variable) {
    writer.u8(variable.type_id);
    writer.bytes(&variable.name);
    writer.u8(variable.version);
    writer.bool(variable.archived);
    write_vec(writer, &variable.data);
}

fn read_variable(reader: &mut Reader) -> Result<Variable, StateError> {
    Ok(Variable {
        type_id: reader.u8()?,
        name: read_name(reader)?,
        version: reader.u8()?,
        archived: reader.bool()?,
        data: read_vec(reader, "usb variable data")?,
    })
}

fn write_command(writer: &mut Writer, command: &Command) {
    match command {
        Command::Send(variable) => {
            writer.u8(0);
            write_variable(writer, variable);
        }
        Command::List => writer.u8(1),
        Command::Receive { type_id, name } => {
            writer.u8(2);
            writer.u8(*type_id);
            writer.bytes(name);
        }
        Command::SendOs {
            data,
            position,
            chunk,
        } => {
            writer.u8(3);
            write_vec(writer, data);
            writer.usize(*position);
            writer.usize(*chunk);
        }
    }
}

fn read_command(reader: &mut Reader) -> Result<Command, StateError> {
    Ok(match reader.choice(COMMAND_KINDS, "usb command")? {
        0 => Command::Send(read_variable(reader)?),
        1 => Command::List,
        2 => Command::Receive {
            type_id: reader.u8()?,
            name: read_name(reader)?,
        },
        _ => {
            let data = read_vec(reader, "usb os image")?;
            Command::SendOs {
                position: reader.usize(data.len(), "usb os position")?,
                chunk: reader.usize(BYTES_LIMIT, "usb os chunk")?,
                data,
            }
        }
    })
}

fn write_header(writer: &mut Writer, header: &Header) {
    write_vec(writer, header.name.as_bytes());
    writer.bool(header.size.is_some());
    writer.u32(header.size.unwrap_or(0));
    writer.bool(header.type_id.is_some());
    writer.u8(header.type_id.unwrap_or(0));
    writer.bool(header.archived);
    writer.u8(header.version);
}

fn read_header(reader: &mut Reader) -> Result<Header, StateError> {
    let name = read_string(reader)?;
    let has_size = reader.bool()?;
    let size = reader.u32()?;
    let has_type = reader.bool()?;
    let type_id = reader.u8()?;
    Ok(Header {
        name,
        size: has_size.then_some(size),
        type_id: has_type.then_some(type_id),
        archived: reader.bool()?,
        version: reader.u8()?,
    })
}

fn write_info(writer: &mut Writer, info: &VariableInfo) {
    writer.u8(info.type_id);
    writer.bytes(&info.name);
    write_vec(writer, info.display_name.as_bytes());
    writer.u32(info.size);
    writer.bool(info.archived);
}

fn read_info(reader: &mut Reader) -> Result<VariableInfo, StateError> {
    Ok(VariableInfo {
        type_id: reader.u8()?,
        name: read_name(reader)?,
        display_name: read_string(reader)?,
        size: reader.u32()?,
        archived: reader.bool()?,
    })
}

fn write_status(writer: &mut Writer, status: &LinkStatus) {
    match status {
        LinkStatus::Idle => writer.u8(0),
        LinkStatus::Busy { .. } => writer.u8(1),
        LinkStatus::Done => writer.u8(2),
        LinkStatus::Failed(error) => {
            writer.u8(3);
            write_error(writer, error);
        }
    }
}

fn read_status(reader: &mut Reader) -> Result<LinkStatus, StateError> {
    Ok(match reader.choice(STATUS_KINDS, "usb link status")? {
        0 => LinkStatus::Idle,
        1 => LinkStatus::Busy {
            progress: 0,
            total: 0,
        },
        2 => LinkStatus::Done,
        _ => LinkStatus::Failed(read_error(reader)?),
    })
}

fn write_list<T>(
    writer: &mut Writer,
    items: impl ExactSizeIterator<Item = T>,
    write: impl Fn(&mut Writer, T),
) {
    writer.usize(items.len());
    for item in items {
        write(writer, item);
    }
}

fn read_list<T>(
    reader: &mut Reader,
    what: &'static str,
    read: impl Fn(&mut Reader) -> Result<T, StateError>,
) -> Result<Vec<T>, StateError> {
    let count = reader.usize(COUNT_LIMIT, what)?;
    (0..count).map(|_| read(reader)).collect()
}

impl Persist for Host {
    fn save(&self, writer: &mut Writer) {
        writer.u8(self.phase as u8);
        writer.u8(self.stage as u8);
        writer.u32(self.wait);
        write_status(writer, &self.status);
        write_list(writer, self.commands.iter(), write_command);
        write_list(writer, self.current.iter(), write_command);
        writer.usize(self.completed);
        writer.usize(self.total);
        writer.usize(self.max_raw);
        write_list(writer, self.out_queue.iter(), |writer, packet| {
            write_vec(writer, packet)
        });
        write_vec(writer, &self.out_current);
        writer.usize(self.out_position);
        write_vec(writer, &self.virtual_out);
        writer.usize(self.virtual_position);
        write_vec(writer, &self.raw_in);
        write_vec(writer, &self.virtual_in);
        write_list(writer, self.header.iter(), write_header);
        write_list(writer, self.listed.iter(), write_info);
        write_list(writer, self.received.iter(), write_variable);
        write_list(writer, self.error.iter(), write_error);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.phase = PHASES[usize::from(reader.choice(PHASES.len() as u8, "usb phase")?)];
        self.stage = STAGES[usize::from(reader.choice(STAGES.len() as u8, "usb stage")?)];
        self.wait = reader.u32()?;
        self.status = read_status(reader)?;
        self.commands = VecDeque::from(read_list(reader, "usb commands", read_command)?);
        self.current = read_list(reader, "usb command", read_command)?
            .into_iter()
            .next();
        self.completed = reader.usize(COUNT_LIMIT, "usb progress")?;
        self.total = reader.usize(COUNT_LIMIT, "usb progress")?;
        self.max_raw = reader.usize(BYTES_LIMIT, "usb buffer size")?;
        self.out_queue = VecDeque::from(read_list(reader, "usb queue", |reader| {
            read_vec(reader, "usb packet")
        })?);
        self.out_current = read_vec(reader, "usb packet")?;
        self.out_position = reader.usize(self.out_current.len(), "usb packet position")?;
        self.virtual_out = read_vec(reader, "usb packet")?;
        self.virtual_position = reader.usize(self.virtual_out.len(), "usb packet position")?;
        self.raw_in = read_vec(reader, "usb packet")?;
        self.virtual_in = read_vec(reader, "usb packet")?;
        self.header = read_list(reader, "usb header", read_header)?
            .into_iter()
            .next();
        self.listed = read_list(reader, "usb listing", read_info)?;
        self.received = read_list(reader, "usb variable", read_variable)?
            .into_iter()
            .next();
        self.error = read_list(reader, "usb link error", read_error)?
            .into_iter()
            .next();
        if self.max_raw <= RAW_HEADER_SIZE {
            return Err(StateError::Invalid("usb buffer size"));
        }
        Ok(())
    }
}

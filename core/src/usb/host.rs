use std::collections::VecDeque;

use crate::{
    tifile::Variable,
    usb::{
        controller::Controller,
        dusb::{self, Header},
        error::LinkError,
        names::{self, NAME_SIZE},
        os,
    },
};

pub const OUT_ENDPOINT: u8 = 2;
pub const IN_ENDPOINT: u8 = 1;

const POWER_TICKS: u32 = 20;
const RESET_TICKS: u32 = 10;
const SET_ADDRESS: [u8; 8] = [0x00, 0x05, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
const SET_CONFIGURATION: [u8; 8] = [0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
const INITIAL_RAW_SIZE: usize = 0x10;
const ERROR_FILE_MISSING: u16 = 0x0006;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariableInfo {
    pub type_id: u8,
    pub name: [u8; NAME_SIZE],
    pub display_name: String,
    pub size: u32,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStatus {
    Idle,
    Busy { progress: usize, total: usize },
    Done,
    Failed(LinkError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Send(Variable),
    List,
    Receive {
        type_id: u8,
        name: [u8; NAME_SIZE],
    },
    SendOs {
        data: Vec<u8>,
        position: usize,
        chunk: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Detached,
    Powering,
    Resetting,
    Addressing,
    Configuring,
    Negotiating,
    Ready,
    Draining,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Ping,
    Request,
    Contents,
    Finish,
    OsBegin,
    OsHeader,
    OsData,
    OsEnd,
}

#[derive(Clone, Debug)]
pub struct Host {
    pub(super) phase: Phase,
    pub(super) stage: Stage,
    pub(super) wait: u32,
    pub(super) status: LinkStatus,
    pub(super) commands: VecDeque<Command>,
    pub(super) current: Option<Command>,
    pub(super) completed: usize,
    pub(super) total: usize,
    pub(super) max_raw: usize,
    pub(super) out_queue: VecDeque<Vec<u8>>,
    pub(super) out_current: Vec<u8>,
    pub(super) out_position: usize,
    pub(super) virtual_out: Vec<u8>,
    pub(super) virtual_position: usize,
    pub(super) raw_in: Vec<u8>,
    pub(super) virtual_in: Vec<u8>,
    pub(super) header: Option<Header>,
    pub(super) listed: Vec<VariableInfo>,
    pub(super) received: Option<Variable>,
    pub(super) error: Option<LinkError>,
}

impl Host {
    pub fn new() -> Host {
        Host {
            phase: Phase::Detached,
            stage: Stage::Ping,
            wait: 0,
            status: LinkStatus::Idle,
            commands: VecDeque::new(),
            current: None,
            completed: 0,
            total: 0,
            max_raw: INITIAL_RAW_SIZE,
            out_queue: VecDeque::new(),
            out_current: Vec::new(),
            out_position: 0,
            virtual_out: Vec::new(),
            virtual_position: 0,
            raw_in: Vec::new(),
            virtual_in: Vec::new(),
            header: None,
            listed: Vec::new(),
            received: None,
            error: None,
        }
    }

    pub fn attached(&self) -> bool {
        self.phase != Phase::Detached
    }

    pub fn status(&self) -> LinkStatus {
        match self.status {
            LinkStatus::Busy { .. } => LinkStatus::Busy {
                progress: self.completed,
                total: self.total,
            },
            ref other => other.clone(),
        }
    }

    pub fn take_listed(&mut self) -> Vec<VariableInfo> {
        std::mem::take(&mut self.listed)
    }

    pub fn take_received(&mut self) -> Option<Variable> {
        self.received.take()
    }

    pub fn start(&mut self, commands: Vec<Command>, controller: &mut Controller) {
        *self = Host::new();
        self.total = commands.len();
        self.commands = commands.into();
        self.status = LinkStatus::Busy {
            progress: 0,
            total: self.total,
        };
        self.phase = Phase::Powering;
        self.wait = POWER_TICKS;
        controller.plug();
    }

    pub fn calculator_reset(&mut self) {
        if self.attached() {
            *self = Host::new();
            self.status = LinkStatus::Failed(LinkError::Reset);
        }
    }

    pub fn fail(&mut self, error: LinkError, controller: &mut Controller) {
        self.received = None;
        self.error = Some(error);
        self.finish(controller);
    }

    pub(super) fn finish(&mut self, controller: &mut Controller) {
        let listed = std::mem::take(&mut self.listed);
        let received = self.received.take();
        let status = match self.error.take() {
            Some(error) => LinkStatus::Failed(error),
            None => LinkStatus::Done,
        };
        *self = Host::new();
        self.listed = listed;
        self.received = received;
        self.status = status;
        controller.unplug();
    }

    pub fn tick(&mut self, controller: &mut Controller) {
        if self.wait == 0 {
            return;
        }
        self.wait -= 1;
        if self.wait != 0 {
            return;
        }
        match self.phase {
            Phase::Powering => {
                controller.bus_reset();
                self.phase = Phase::Resetting;
                self.wait = RESET_TICKS;
            }
            Phase::Resetting => {
                controller.setup(SET_ADDRESS);
                self.phase = Phase::Addressing;
            }
            _ => {}
        }
    }

    pub fn status_stage(&mut self, controller: &mut Controller) {
        match self.phase {
            Phase::Addressing => {
                controller.setup(SET_CONFIGURATION);
                self.phase = Phase::Configuring;
            }
            Phase::Configuring => {
                self.phase = Phase::Negotiating;
                self.queue_raw(dusb::buffer_request(), controller);
            }
            _ => {}
        }
    }

    pub(super) fn next_command(&mut self, controller: &mut Controller) {
        match self.commands.pop_front() {
            Some(command) => {
                let ping = match command {
                    Command::SendOs { .. } => os::ping(),
                    _ => dusb::ping(),
                };
                self.current = Some(command);
                self.stage = Stage::Ping;
                self.send_virtual(dusb::VIRTUAL_PING, &ping, controller);
            }
            None if self.out_current.is_empty() => self.finish(controller),
            None => self.phase = Phase::Draining,
        }
    }

    pub(super) fn complete_command(&mut self, controller: &mut Controller) {
        self.completed += 1;
        self.current = None;
        self.header = None;
        self.next_command(controller);
    }

    pub(super) fn on_virtual_sent(&mut self, controller: &mut Controller) {
        if self.stage == Stage::Finish {
            self.complete_command(controller);
        }
    }

    fn begin_request(&mut self, controller: &mut Controller) {
        let (kind, payload) = match &self.current {
            Some(Command::Send(variable)) => {
                let Some(name) = names::to_utf8(variable.type_id, &variable.name) else {
                    return self.fail(LinkError::InvalidName, controller);
                };
                let payload = dusb::request_to_send(
                    &name,
                    variable.data.len() as u32,
                    variable.type_id,
                    variable.archived,
                    variable.version,
                );
                (dusb::VIRTUAL_REQUEST_TO_SEND, payload)
            }
            Some(Command::List) => (dusb::VIRTUAL_DIRECTORY_REQUEST, dusb::directory_request()),
            Some(Command::Receive { type_id, name }) => {
                let Some(text) = names::to_utf8(*type_id, name) else {
                    return self.fail(LinkError::InvalidName, controller);
                };
                (
                    dusb::VIRTUAL_VARIABLE_REQUEST,
                    dusb::variable_request(&text, *type_id),
                )
            }
            Some(Command::SendOs { .. }) | None => {
                return self.fail(LinkError::Malformed("command"), controller);
            }
        };
        self.stage = Stage::Request;
        self.send_virtual(kind, &payload, controller);
    }

    pub(super) fn on_virtual(&mut self, kind: u16, data: &[u8], controller: &mut Controller) {
        if kind == dusb::VIRTUAL_ERROR {
            let code = dusb::parse_error(data);
            let missing =
                code == ERROR_FILE_MISSING && matches!(self.current, Some(Command::Receive { .. }));
            self.error = Some(if missing {
                LinkError::NotFound
            } else {
                LinkError::Calculator(code)
            });
            self.commands.clear();
            self.current = None;
            return self.next_command(controller);
        }
        if matches!(self.current, Some(Command::SendOs { .. })) {
            return self.on_os_virtual(kind, data, controller);
        }
        match (self.stage, kind, &self.current) {
            (Stage::Ping, dusb::VIRTUAL_MODE_SET, _) => self.begin_request(controller),
            (Stage::Request, dusb::VIRTUAL_DATA_ACKNOWLEDGE, Some(Command::Send(variable))) => {
                let contents = variable.data.clone();
                self.stage = Stage::Contents;
                self.send_virtual(dusb::VIRTUAL_VARIABLE_CONTENTS, &contents, controller);
            }
            (Stage::Contents, dusb::VIRTUAL_DATA_ACKNOWLEDGE, Some(Command::Send(_))) => {
                self.stage = Stage::Finish;
                self.send_virtual(dusb::VIRTUAL_END_OF_TRANSMISSION, &[], controller);
            }
            (Stage::Request, dusb::VIRTUAL_VARIABLE_HEADER, Some(Command::List)) => {
                let Some(header) = dusb::parse_header(data) else {
                    return self.fail(LinkError::Malformed("variable header"), controller);
                };
                if let Some(info) = listed_info(&header) {
                    self.listed.push(info);
                }
            }
            (Stage::Request, dusb::VIRTUAL_END_OF_TRANSMISSION, Some(Command::List)) => {
                self.complete_command(controller)
            }
            (Stage::Request, dusb::VIRTUAL_VARIABLE_HEADER, Some(Command::Receive { .. })) => {
                let Some(header) = dusb::parse_header(data) else {
                    return self.fail(LinkError::Malformed("variable header"), controller);
                };
                self.header = Some(header);
                self.stage = Stage::Contents;
            }
            (
                Stage::Contents,
                dusb::VIRTUAL_VARIABLE_CONTENTS,
                Some(Command::Receive { type_id, name }),
            ) => {
                let header = self.header.take().unwrap_or_default();
                self.received = Some(Variable {
                    type_id: *type_id,
                    name: *name,
                    version: header.version,
                    archived: header.archived,
                    data: data.to_vec(),
                });
                self.complete_command(controller);
            }
            _ => self.fail(LinkError::UnexpectedPacket(kind), controller),
        }
    }
}

fn listed_info(header: &Header) -> Option<VariableInfo> {
    let type_id = header.type_id?;
    Some(VariableInfo {
        type_id,
        name: names::from_utf8(type_id, &header.name).unwrap_or([0; NAME_SIZE]),
        display_name: header.name.clone(),
        size: header.size.unwrap_or(0),
        archived: header.archived,
    })
}

impl Default for Host {
    fn default() -> Host {
        Host::new()
    }
}

use crate::{
    calc::Calc,
    flashfile::{FlashFile, FlashKind},
    tifile::{TYPE_APPLICATION, Variable},
    usb::{Command, NAME_SIZE, display_name},
};

pub use crate::usb::{LinkError, LinkStatus, VariableInfo};

const MAX_VARIABLE_SIZE: usize = u16::MAX as usize;
const MAX_FLASH_SIZE: usize = 0x40_0000;

fn checked_name(type_id: u8, name: &[u8]) -> Result<[u8; NAME_SIZE], LinkError> {
    if name.len() > NAME_SIZE {
        return Err(LinkError::InvalidName);
    }
    let mut padded = [0; NAME_SIZE];
    padded[..name.len()].copy_from_slice(name);
    display_name(type_id, &padded).ok_or(LinkError::InvalidName)?;
    Ok(padded)
}

impl Calc {
    pub fn send_variables(&mut self, variables: &[Variable]) -> Result<(), LinkError> {
        let mut commands = Vec::with_capacity(variables.len());
        for variable in variables {
            checked_name(variable.type_id, &variable.name)?;
            if variable.data.len() > MAX_VARIABLE_SIZE {
                return Err(LinkError::TooLarge);
            }
            commands.push(Command::Send(variable.clone()));
        }
        self.usb.start_link(commands, &mut self.schedule)
    }

    pub fn send_flash_file(&mut self, flash: &FlashFile) -> Result<(), LinkError> {
        if flash.data.len() > MAX_FLASH_SIZE {
            return Err(LinkError::TooLarge);
        }
        let command = match flash.kind {
            FlashKind::Application => Command::Send(Variable {
                type_id: TYPE_APPLICATION,
                name: checked_name(TYPE_APPLICATION, &flash.name)?,
                version: 0,
                archived: true,
                data: flash.data.clone(),
            }),
            FlashKind::OperatingSystem => Command::SendOs {
                data: flash.data.clone(),
                position: 0,
                chunk: 0,
            },
        };
        self.usb.start_link(vec![command], &mut self.schedule)
    }

    pub fn send_flash_file_blocking(
        &mut self,
        flash: &FlashFile,
        max_frames: u64,
    ) -> Result<(), LinkError> {
        self.send_flash_file(flash)?;
        self.run_link(max_frames)
    }

    pub fn link_status(&self) -> LinkStatus {
        self.usb.link_status()
    }

    pub fn cancel_link(&mut self) {
        self.usb.cancel_link(LinkError::Timeout, &mut self.schedule);
    }

    pub fn send_variables_blocking(
        &mut self,
        variables: &[Variable],
        max_frames: u64,
    ) -> Result<(), LinkError> {
        self.send_variables(variables)?;
        self.run_link(max_frames)
    }

    pub fn list_variables(&mut self, max_frames: u64) -> Result<Vec<VariableInfo>, LinkError> {
        self.usb
            .start_link(vec![Command::List], &mut self.schedule)?;
        self.run_link(max_frames)?;
        Ok(self.usb.take_listed())
    }

    pub fn receive_variable(
        &mut self,
        type_id: u8,
        name: &[u8],
        max_frames: u64,
    ) -> Result<Variable, LinkError> {
        let name = checked_name(type_id, name)?;
        self.usb
            .start_link(vec![Command::Receive { type_id, name }], &mut self.schedule)?;
        self.run_link(max_frames)?;
        self.usb.take_received().ok_or(LinkError::NotFound)
    }

    fn run_link(&mut self, max_frames: u64) -> Result<(), LinkError> {
        for _ in 0..max_frames {
            match self.link_status() {
                LinkStatus::Busy { .. } => {
                    self.run_frame();
                }
                LinkStatus::Failed(error) => return Err(error),
                LinkStatus::Idle | LinkStatus::Done => return Ok(()),
            }
        }
        match self.link_status() {
            LinkStatus::Busy { .. } => {
                self.cancel_link();
                Err(LinkError::Timeout)
            }
            LinkStatus::Failed(error) => Err(error),
            LinkStatus::Idle | LinkStatus::Done => Ok(()),
        }
    }
}

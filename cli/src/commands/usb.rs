use std::path::Path;

use cebox_core::peripherals::Ethernet;
use serde_json::json;

use crate::{
    commands::{Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace, parameter},
    network::{Network, aliases_with_defaults, parse_alias},
    passthrough::{self, Passthrough},
    storage,
};

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::Failed(error.to_string())
}

fn attach(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let kind = arguments.required_string("device")?;
    let path = arguments.string("path")?;
    let aliases = arguments
        .strings("aliases")?
        .iter()
        .map(|pair| {
            let (guest, host) = pair.split_once('=').ok_or_else(|| {
                CommandError::Invalid("aliases", format!("{pair} is not guest=host"))
            })?;
            parse_alias(guest, host).map_err(|reason| CommandError::Invalid("aliases", reason))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let aliases = aliases_with_defaults(aliases)
        .map_err(|reason| CommandError::Invalid("aliases", reason))?;
    let needs_path = |what: &'static str| path.ok_or(CommandError::Missing(what));
    let session = workspace.session(arguments)?;
    let calc = &mut session.calc;
    let mut report = Vec::new();
    match kind {
        "ethernet" => calc.attach_usb(Box::new(Ethernet::new())).map_err(failed)?,
        "wifi" => calc.attach_wifi_bridge().map_err(failed)?,
        "disk" => {
            let disk = storage::image_disk(Path::new(needs_path("path")?)).map_err(failed)?;
            calc.attach_usb(Box::new(disk)).map_err(failed)?;
        }
        "folder" => {
            let (disk, skipped) =
                storage::folder_disk(Path::new(needs_path("path")?)).map_err(failed)?;
            report = skipped;
            calc.attach_usb(Box::new(disk)).map_err(failed)?;
        }
        "passthrough" => {
            let device = Passthrough::open(needs_path("path")?).map_err(failed)?;
            calc.attach_usb(Box::new(device)).map_err(failed)?;
        }
        other => {
            return Err(CommandError::Invalid(
                "device",
                format!("{other} is not one of ethernet, wifi, disk, folder, passthrough"),
            ));
        }
    }
    session.network = session
        .calc
        .network_wire()
        .map(|wire| Network::start_with(wire, aliases));
    Ok(Output::value(
        json!({ "attached": kind, "skipped": report }),
    ))
}

fn detach(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let session = workspace.session(arguments)?;
    let removed = session.calc.detach_usb().is_some() | session.calc.detach_wifi_bridge();
    session.network = None;
    Ok(Output::value(json!({ "detached": removed })))
}

fn devices(_: &mut Workspace, _: &Arguments) -> CommandResult {
    let listed = passthrough::list().map_err(failed)?;
    Ok(Output::value(json!({ "devices": listed })))
}

const SESSION: &str = "session name, default \"main\"";

pub static SPECS: [Spec; 3] = [
    Spec {
        name: "usb_attach",
        description: "Plug a device into the calculator's USB port. ethernet (CDC-ECM adapter) and wifi (lwIP-CE Wi-Fi bridge) reach the network through a built-in NAT: DHCP gives 10.0.2.15, 10.0.2.2 is this computer. disk takes a raw image path, folder shares a host folder as a FAT32 stick, passthrough takes vid:pid or bus-port of a real device.",
        parameters: &[
            parameter(
                "device",
                Kind::String,
                true,
                "ethernet, wifi, disk, folder or passthrough",
            ),
            parameter(
                "path",
                Kind::String,
                false,
                "image file, folder, or vid:pid / bus-port",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: attach,
    },
    Spec {
        name: "usb_detach",
        description: "Unplug whatever is in the USB port. A shared folder is saved first.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: detach,
    },
    Spec {
        name: "usb_devices",
        description: "List USB devices on this computer that passthrough can use.",
        parameters: &[],
        handler: devices,
    },
];

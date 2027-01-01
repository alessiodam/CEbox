use std::{fs, path::Path, rc::Rc};

use cebox_core::{
    Calc, LCD_HEIGHT, LCD_WIDTH, Revision, automation::fnv1a, disassembler::Symbols, find_key,
    peripherals::Ethernet, png,
};
use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods, Variadic};

use crate::{
    network::{Link, Network, aliases_with_defaults, bridge, parse_alias},
    script::{
        coprocessor, debugging,
        environment::{environment, read_limited},
        image, inspect,
        running::{press, run},
        typing,
    },
};

pub const FRAMES_PER_SECOND: u64 = 60;
pub const BOOT_FRAMES: u64 = 4 * FRAMES_PER_SECOND;
const MAX_ROM_BYTES: u64 = 0x40_0000;
const MAX_STATE_BYTES: u64 = 0x80_0000;
const MAX_PNG_BYTES: u64 = 0x100_0000;
const MAX_MACHINES: usize = 64;

pub struct Calculator {
    pub calc: Calc,
    pub symbols: Symbols,
    pub network: Option<Network>,
    _token: Rc<()>,
}

pub struct Snapshot {
    calc: Calc,
    _token: Rc<()>,
}

impl UserData for Snapshot {}

pub fn failure(error: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(error.to_string())
}

fn token(lua: &Lua) -> mlua::Result<Rc<()>> {
    let machines = environment(lua)?.machines.clone();
    if Rc::strong_count(&machines) > MAX_MACHINES {
        lua.gc_collect()?;
        lua.gc_collect()?;
    }
    if Rc::strong_count(&machines) > MAX_MACHINES {
        return Err(mlua::Error::runtime(format!(
            "at most {MAX_MACHINES} calculators and snapshots can exist at once"
        )));
    }
    Ok(machines)
}

impl Calculator {
    pub fn new(lua: &Lua, calc: Calc) -> mlua::Result<Calculator> {
        Ok(Calculator {
            calc,
            symbols: Symbols::new(),
            network: None,
            _token: token(lua)?,
        })
    }
}

pub fn boot(calc: &mut Calc) -> Result<(), String> {
    calc.run_frames(BOOT_FRAMES)
        .map_err(|error| format!("booting stopped early: {error}"))?;
    calc.wait_for_idle()
        .map_err(|error| format!("booting stopped early: {error}"))?;
    Ok(())
}

pub fn load_rom(path: &Path) -> Result<Calc, String> {
    load_rom_as(path, None)
}

fn load_rom_as(path: &Path, revision: Option<Revision>) -> Result<Calc, String> {
    let image = read_limited(path, MAX_ROM_BYTES).map_err(|error| error.to_string())?;
    Calc::with_revision(&image, revision)
        .map_err(|error| format!("failed to load {}: {error}", path.display()))
}

pub fn open(lua: &Lua, options: Option<Table>) -> mlua::Result<Calculator> {
    let rom: Option<String> = options
        .as_ref()
        .map(|table| table.get("rom"))
        .transpose()?
        .flatten();
    let state: Option<String> = options
        .as_ref()
        .map(|table| table.get("state"))
        .transpose()?
        .flatten();
    let boot_wanted: bool = options
        .as_ref()
        .map(|table| table.get::<Option<bool>>("boot"))
        .transpose()?
        .flatten()
        .unwrap_or(true);
    let revision = options
        .as_ref()
        .map(|table| table.get::<Option<String>>("revision"))
        .transpose()?
        .flatten()
        .map(|name| {
            Revision::from_name(&name)
                .ok_or_else(|| failure(format!("revision {name} is not pre-a, i or m")))
        })
        .transpose()?;
    if let Some(state) = state {
        let path = environment(lua)?.resolve(&state)?;
        let bytes = read_limited(&path, MAX_STATE_BYTES)?;
        let calc = Calc::load_state(&bytes)
            .map_err(|error| failure(format!("failed to load {state}: {error}")))?;
        return Calculator::new(lua, calc);
    }
    if let Some(rom) = rom {
        let path = environment(lua)?.resolve(&rom)?;
        let mut calc = load_rom_as(&path, revision).map_err(failure)?;
        if boot_wanted {
            boot(&mut calc).map_err(failure)?;
        }
        return Calculator::new(lua, calc);
    }
    let cached = if boot_wanted && revision.is_none() {
        environment(lua)?.booted.borrow().clone()
    } else {
        None
    };
    if let Some(calc) = cached {
        return Calculator::new(lua, calc);
    }
    let path = environment(lua)?.rom.clone().ok_or_else(|| {
        failure("no rom: pass rom= to cebox.open, use --rom, set CEBOX_ROM or add rom = \"...\" to cebox.toml")
    })?;
    let mut calc = load_rom_as(&path, revision).map_err(failure)?;
    if boot_wanted {
        boot(&mut calc).map_err(failure)?;
        if revision.is_none() {
            *environment(lua)?.booted.borrow_mut() = Some(calc.clone());
        }
    }
    Calculator::new(lua, calc)
}

fn write_png(lua: &Lua, path: &str, pixels: &[u32]) -> mlua::Result<()> {
    let resolved = environment(lua)?.resolve(path)?;
    fs::write(&resolved, png::encode(pixels, LCD_WIDTH, LCD_HEIGHT))
        .map_err(|error| failure(format!("failed to write {path}: {error}")))
}

pub fn read_png(lua: &Lua, path: &str) -> mlua::Result<image::Image> {
    let resolved = environment(lua)?.resolve(path)?;
    let bytes = read_limited(&resolved, MAX_PNG_BYTES)?;
    image::decode(&bytes).map_err(|error| failure(format!("{path}: {error}")))
}

impl UserData for Calculator {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("press", |lua, this, names: Variadic<String>| {
            press(lua, &mut this.calc, &names)
        });
        methods.add_method_mut("type", |lua, this, text: String| {
            let names = typing::keys_for(&text).map_err(failure)?;
            press(lua, &mut this.calc, &names)
        });
        methods.add_method_mut("key", |_, this, (name, down): (String, bool)| {
            let key = find_key(&name)
                .ok_or_else(|| failure(format!("{name} is not a calculator key")))?;
            this.calc.key(key.row, key.column, down);
            Ok(())
        });
        methods.add_method_mut("run", |lua, this, options: Option<Table>| {
            run(lua, this, options)
        });
        methods.add_method("screenshot", |lua, this, path: String| {
            write_png(lua, &path, &this.calc.screen())
        });
        methods.add_method("screen_hash", |_, this, ()| {
            Ok(format!("{:016X}", fnv1a(&this.calc.screen())))
        });
        methods.add_method(
            "screen_matches",
            |lua, this, (path, tolerance): (String, Option<f64>)| {
                let reference = read_png(lua, &path)?;
                let fraction = image::differing_fraction(&reference, &this.calc.screen());
                Ok(match fraction {
                    Some(fraction) => (fraction <= tolerance.unwrap_or(0.0), fraction),
                    None => (false, 1.0),
                })
            },
        );
        methods.add_method("snapshot", |lua, this, ()| {
            Ok(Snapshot {
                calc: this.calc.clone(),
                _token: token(lua)?,
            })
        });
        methods.add_method_mut("restore", |_, this, snapshot: AnyUserData| {
            this.calc = snapshot.borrow::<Snapshot>()?.calc.clone();
            Ok(())
        });
        methods.add_method("clone", |lua, this, ()| {
            Calculator::new(lua, this.calc.clone())
        });
        methods.add_method("save_state", |lua, this, path: String| {
            let resolved = environment(lua)?.resolve(&path)?;
            fs::write(&resolved, this.calc.save_state())
                .map_err(|error| failure(format!("failed to write {path}: {error}")))
        });
        methods.add_method("cycles", |_, this, ()| {
            Ok(this.calc.schedule.total_cycles())
        });
        methods.add_method("frames", |_, this, ()| Ok(this.calc.frames));
        methods.add_method_mut(
            "usb_attach",
            |lua, this, (kind, argument): (String, Option<mlua::Value>)| {
                let (path, link) = attach_options(argument)?;
                let networked = match kind.as_str() {
                    "ethernet" => {
                        this.calc
                            .attach_usb(Box::new(Ethernet::new()))
                            .map_err(failure)?;
                        true
                    }
                    "wifi" => {
                        this.calc.attach_wifi_bridge().map_err(failure)?;
                        true
                    }
                    "disk" => {
                        let path = path
                            .ok_or_else(|| failure("usb_attach(\"disk\", path) needs an image"))?;
                        let resolved = environment(lua)?.resolve(&path)?;
                        let disk = crate::storage::image_disk(&resolved).map_err(failure)?;
                        this.calc.attach_usb(Box::new(disk)).map_err(failure)?;
                        false
                    }
                    "folder" => {
                        let path = path.ok_or_else(|| {
                            failure("usb_attach(\"folder\", path) needs a folder")
                        })?;
                        let resolved = environment(lua)?.resolve(&path)?;
                        let (disk, _) = crate::storage::folder_disk(&resolved).map_err(failure)?;
                        this.calc.attach_usb(Box::new(disk)).map_err(failure)?;
                        false
                    }
                    "passthrough" => {
                        let wanted = path.ok_or_else(|| {
                            failure("usb_attach(\"passthrough\", \"vid:pid\") needs a device")
                        })?;
                        let device = crate::passthrough::Passthrough::open(&wanted).map_err(failure)?;
                        this.calc.attach_usb(Box::new(device)).map_err(failure)?;
                        false
                    }
                    _ => {
                        return Err(failure(format!(
                            "{kind} is not a USB device CEbox emulates, use ethernet, wifi, disk, folder or passthrough"
                        )));
                    }
                };
                this.network = networked
                    .then(|| {
                        this.calc
                            .network_wire()
                            .map(|wire| Network::start_with(wire, link))
                    })
                    .flatten();
                Ok(())
            },
        );
        methods.add_method_mut("usb_detach", |_, this, ()| {
            this.calc.detach_usb();
            this.calc.detach_wifi_bridge();
            this.network = None;
            Ok(())
        });
        methods.add_method_mut("reset", |_, this, ()| {
            this.calc.reset();
            Ok(())
        });
        inspect::add_methods(methods);
        coprocessor::add_methods(methods);
        debugging::add_methods(methods);
    }
}

fn attach_options(argument: Option<mlua::Value>) -> mlua::Result<(Option<String>, Link)> {
    let nat = || -> mlua::Result<Link> {
        Ok(Link::Nat(
            aliases_with_defaults(Vec::new()).map_err(failure)?,
        ))
    };
    let table = match argument {
        None | Some(mlua::Value::Nil) => return Ok((None, nat()?)),
        Some(mlua::Value::String(path)) => {
            return Ok((Some(path.to_str()?.to_string()), nat()?));
        }
        Some(mlua::Value::Table(table)) => table,
        Some(_) => return Err(failure("usb_attach takes a path or an options table")),
    };
    let path = table.get::<Option<String>>("path")?;
    if let Some(peer) = table.get::<Option<String>>("bridge")? {
        let options = bridge::parse_options(
            &peer,
            table.get::<Option<String>>("address")?.as_deref(),
            table.get::<Option<String>>("gateway")?.as_deref(),
            table.get::<Option<String>>("dns")?.as_deref(),
        )
        .map_err(failure)?;
        return Ok((path, Link::Bridge(options)));
    }
    let mut aliases = Vec::new();
    if let Some(map) = table.get::<Option<Table>>("aliases")? {
        for pair in map.pairs::<String, String>() {
            let (guest, host) = pair?;
            aliases.push(parse_alias(&guest, &host).map_err(failure)?);
        }
    }
    Ok((
        path,
        Link::Nat(aliases_with_defaults(aliases).map_err(failure)?),
    ))
}

pub fn module(lua: &Lua) -> mlua::Result<Table> {
    let module = lua.create_table()?;
    module.set(
        "open",
        lua.create_function(|lua, options: Option<Table>| open(lua, options))?,
    )?;
    let keys = lua.create_table()?;
    for key in cebox_core::KEYS {
        keys.push(key.name)?;
    }
    module.set("keys", keys)?;
    module.set("version", env!("CARGO_PKG_VERSION"))?;
    module.set("frames_per_second", FRAMES_PER_SECOND)?;
    Ok(module)
}

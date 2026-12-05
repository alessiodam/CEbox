mod capture;
mod clipboard;
mod debugger;
mod emulator;
mod faces;
mod files;
mod keymap;
mod keys;
mod layout;
mod logo;
mod projects;
mod raster;
mod recent;
mod recording;
mod scripts;
mod session;
mod settings;
mod settings_view;
mod shell;
mod theme;
mod transfers;
mod usb_view;
mod variables;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use cebox_core::Calc;
use gpui::{
    App, AppContext, Bounds, PathPromptOptions, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

use crate::{
    emulator::Emulator,
    layout::{Layout, Panel},
    settings::{Settings, config_path, write_config},
    shell::{MINIMUM_HEIGHT, MINIMUM_WIDTH, Shell, WINDOW_HEIGHT, WINDOW_WIDTH},
};

const ROM_FILE: &str = "rom-path";
const STATE_EXTENSION: &str = "cebox";
const SESSION_TITLE: &str = "last session";

fn remembered_rom() -> Option<PathBuf> {
    let text = fs::read_to_string(config_path(ROM_FILE)?).ok()?;
    let path = PathBuf::from(text.trim());
    path.is_file().then_some(path)
}

pub fn startup_rom() -> Option<PathBuf> {
    Settings::load()
        .rom
        .filter(|path| path.is_file())
        .or_else(remembered_rom)
}

pub fn remember_rom(path: &Path) {
    let _ = write_config(ROM_FILE, &path.to_string_lossy());
    recent::add(path);
}

fn file_title(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_state(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == STATE_EXTENSION)
}

fn load(path: &Path, sram_seed: Option<&str>) -> Result<Calc, String> {
    let image =
        fs::read(path).map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    if is_state(path) {
        if sram_seed.is_some() {
            return Err(
                "--sram-seed applies when opening a ROM; saved states already contain their seed"
                    .to_string(),
            );
        }
        return Calc::load_state(&image)
            .map_err(|error| format!("failed to load {}: {error}", path.display()));
    }
    Calc::with_revision_and_sram_seed(&image, Settings::load().revision, sram_seed)
        .map_err(|error| format!("failed to load {}: {error}", path.display()))
}

fn open_calculator(calc: Calc, title: String, layout: Layout, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("cebox".to_string()),
        icon: logo::window_icon(),
        window_min_size: Some(size(px(MINIMUM_WIDTH), px(MINIMUM_HEIGHT))),
        titlebar: Some(TitlebarOptions {
            title: Some("CEbox".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let emulator = Emulator::start(calc);
    let settings = cx.global::<Settings>().clone();
    emulator.with(|machine| {
        machine.speed_percent = settings.speed;
        machine.set_battery(settings.battery);
        machine.set_ghosting(settings.ghosting);
        machine.set_dma(settings.dma);
        machine.response_weight = crate::emulator::response_weight(settings.response_ms);
        if let Err(message) = machine.attach(&settings.usb) {
            eprintln!("{message}");
        }
    });
    let saving = emulator.clone();
    let opened = cx.open_window(options, |window, cx| {
        window.on_window_should_close(cx, move |_, _| {
            session::save_on_exit(&saving);
            true
        });
        let view = cx.new(|cx| Shell::new(emulator, title, layout, cx));
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        view
    });
    if let Err(error) = opened {
        eprintln!("failed to open the window: {error}");
        cx.quit();
    }
}

fn startup_layout(debugger: bool, panel: Option<Panel>) -> Layout {
    let mut layout = if debugger {
        Layout::debug()
    } else {
        Layout::load().unwrap_or_else(Layout::play)
    };
    if let Some(panel) = panel {
        layout.show(panel);
    }
    layout
}

fn choose_rom(layout: Layout, sram_seed: Option<String>, cx: &mut App) {
    let prompt = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open ROM".into()),
    });
    cx.spawn(async move |cx| {
        let chosen = prompt.await.ok().and_then(Result::ok).flatten();
        let Some(path) = chosen.and_then(|paths| paths.into_iter().next()) else {
            cx.update(|cx| cx.quit());
            return;
        };
        cx.update(|cx| match load(&path, sram_seed.as_deref()) {
            Ok(calc) => {
                if is_state(&path) {
                    recent::add(&path);
                } else {
                    remember_rom(&path);
                }
                open_calculator(calc, file_title(&path), layout, cx);
            }
            Err(message) => {
                eprintln!("{message}");
                cx.quit();
            }
        });
    })
    .detach();
}

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let debugger = arguments.iter().any(|argument| argument == "--debugger");
    let fresh = arguments.iter().any(|argument| argument == "--fresh");
    let sram_seed = arguments
        .iter()
        .filter_map(|argument| argument.to_str()?.strip_prefix("--sram-seed="))
        .next()
        .map(str::to_string);
    let panel = arguments
        .iter()
        .filter_map(|argument| argument.to_str()?.strip_prefix("--panel="))
        .find_map(Panel::from_name);
    let layout = startup_layout(debugger, panel);
    let requested = arguments
        .clone()
        .into_iter()
        .find(|argument| !argument.to_string_lossy().starts_with("--"))
        .map(PathBuf::from);
    let restored =
        (requested.is_none() && sram_seed.is_none() && !fresh && Settings::load().restore)
            .then(session::saved)
            .flatten()
            .and_then(|path| match load(&path, None) {
                Ok(calc) => Some((calc, SESSION_TITLE.to_string())),
                Err(message) => {
                    eprintln!("{message}, starting from the ROM instead");
                    None
                }
            });
    let initial = restored.or_else(|| startup(requested.clone(), sram_seed.as_deref()));
    if requested.is_some() && initial.is_none() {
        return ExitCode::from(1);
    }
    gpui_platform::application().run(move |cx: &mut App| {
        cx.set_global(Settings::load());
        match initial {
            Some((calc, title)) => open_calculator(calc, title, layout, cx),
            None => choose_rom(layout, sram_seed.clone(), cx),
        }
    });
    ExitCode::SUCCESS
}

fn startup(requested: Option<PathBuf>, sram_seed: Option<&str>) -> Option<(Calc, String)> {
    match requested.or_else(startup_rom) {
        Some(path) => match load(&path, sram_seed).map(|calc| (calc, file_title(&path))) {
            Ok(loaded) => {
                if is_state(&path) {
                    recent::add(&path);
                } else {
                    remember_rom(&path);
                }
                Some(loaded)
            }
            Err(message) => {
                eprintln!("{message}");
                None
            }
        },
        None => None,
    }
}

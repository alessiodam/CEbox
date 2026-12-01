use cebox::{
    network::{DNS, GATEWAY, GUEST},
    passthrough,
};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, PathPromptOptions, Render, SharedString, Window,
    div, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    settings::{Settings, UsbDevice},
    theme::{COLOR_GOOD, COLOR_MUTED, COLOR_TEXT, button, card, row, toggle_button},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Nothing,
    Ethernet,
    Bridge,
    Disk,
    Folder,
    Physical,
}

const KINDS: [(Kind, &str); 6] = [
    (Kind::Nothing, "Nothing"),
    (Kind::Ethernet, "Ethernet adapter"),
    (Kind::Bridge, "Wi-Fi bridge"),
    (Kind::Disk, "Disk image"),
    (Kind::Folder, "Folder"),
    (Kind::Physical, "Physical device"),
];

fn kind_of(device: &UsbDevice) -> Kind {
    match device {
        UsbDevice::None => Kind::Nothing,
        UsbDevice::Ethernet => Kind::Ethernet,
        UsbDevice::WifiBridge => Kind::Bridge,
        UsbDevice::Disk(_) => Kind::Disk,
        UsbDevice::Folder(_) => Kind::Folder,
        UsbDevice::Passthrough(_) => Kind::Physical,
    }
}

pub struct UsbView {
    emulator: Emulator,
    pub focus: FocusHandle,
    message: Option<String>,
    devices: Option<Vec<String>>,
}

fn hint(text: impl Into<SharedString>) -> Div {
    div().text_color(rgb(COLOR_MUTED)).child(text.into())
}

fn status(text: impl Into<SharedString>, good: bool) -> Div {
    div()
        .text_color(rgb(if good { COLOR_GOOD } else { COLOR_TEXT }))
        .child(text.into())
}

impl UsbView {
    pub fn new(emulator: Emulator, cx: &mut Context<UsbView>) -> UsbView {
        UsbView {
            emulator,
            focus: cx.focus_handle(),
            message: None,
            devices: None,
        }
    }

    fn choose(&mut self, device: UsbDevice, cx: &mut Context<UsbView>) {
        let result = self.emulator.with(|machine| {
            machine.detach_usb();
            machine.attach(&device)
        });
        self.devices = None;
        let failed = matches!(result, Some(Err(_)));
        self.message = match result {
            Some(Ok(())) => None,
            Some(Err(message)) => Some(message),
            None => Some("the emulator stopped".to_string()),
        };
        if !failed {
            let settings = cx.global_mut::<Settings>();
            settings.usb = device;
            if let Err(message) = settings.save() {
                self.message = Some(message);
            }
        }
        cx.notify();
    }

    fn pick(&mut self, kind: Kind, cx: &mut Context<UsbView>) {
        match kind {
            Kind::Nothing => self.choose(UsbDevice::None, cx),
            Kind::Ethernet => self.choose(UsbDevice::Ethernet, cx),
            Kind::Bridge => self.choose(UsbDevice::WifiBridge, cx),
            Kind::Physical => {
                self.devices = Some(passthrough::list().unwrap_or_else(|error| vec![error]));
                cx.notify();
            }
            Kind::Disk | Kind::Folder => {
                let folder = kind == Kind::Folder;
                let receiver = cx.prompt_for_paths(PathPromptOptions {
                    files: !folder,
                    directories: folder,
                    multiple: false,
                    prompt: Some(
                        if folder {
                            "Share this folder"
                        } else {
                            "Use this disk image"
                        }
                        .into(),
                    ),
                });
                cx.spawn(async move |this, cx| {
                    let Some(path) = receiver
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .and_then(|paths| paths.into_iter().next())
                    else {
                        return;
                    };
                    let device = if folder {
                        UsbDevice::Folder(path)
                    } else {
                        UsbDevice::Disk(path)
                    };
                    let _ = this.update(cx, |view, cx| view.choose(device, cx));
                })
                .detach();
            }
        }
    }

    fn details(&self, device: &UsbDevice, cx: &mut Context<UsbView>) -> Option<Div> {
        match device {
            UsbDevice::None => None,
            UsbDevice::Ethernet => {
                let (configured, link) = self
                    .emulator
                    .with(|machine| {
                        machine
                            .calc
                            .ethernet()
                            .map(|adapter| (adapter.configured(), adapter.link()))
                    })
                    .flatten()?;
                let text = match (configured, link) {
                    (false, _) => "Waiting for a program to set up the adapter",
                    (true, true) => "Set up by the calculator, cable connected",
                    (true, false) => "Set up by the calculator, cable unplugged",
                };
                Some(
                    card("Ethernet adapter")
                        .child(status(text, configured))
                        .child(row().child(
                            toggle_button("usb-link", "Cable connected", link).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.emulator.with(|machine| {
                                        if let Some(adapter) = machine.calc.ethernet() {
                                            adapter.set_link(!link);
                                        }
                                    });
                                    cx.notify();
                                }),
                            ),
                        ))
                        .child(hint(format!(
                            "Built-in network: the calculator gets {GUEST} over DHCP. {GATEWAY} is this computer (its localhost), {DNS} answers DNS. Nothing needs root or setup."
                        ))),
                )
            }
            UsbDevice::WifiBridge => {
                let joined = self
                    .emulator
                    .with(|machine| machine.calc.wifi_bridge().map(|bridge| bridge.radio.connected))
                    .flatten()
                    .unwrap_or(false);
                Some(
                    card("Wi-Fi bridge")
                        .child(status(
                            if joined {
                                "Joined the network CEbox"
                            } else {
                                "Waiting for an lwIP-CE program"
                            },
                            joined,
                        ))
                        .child(hint(
                            "Plays the lwIP-CE ESP32 bridge: the calculator is the USB device, sees one network called CEbox and reaches the internet through the same built-in network as the Ethernet adapter. Crypto offload is on, so TLS handshakes take seconds, not minutes.",
                        )),
                )
            }
            UsbDevice::Disk(path) => Some(
                card("Disk image")
                    .child(status(path.display().to_string(), true))
                    .child(hint("Writes go straight to the image file. It needs an MBR partition table, like a USB stick.")),
            ),
            UsbDevice::Folder(path) => Some(
                card("Shared folder")
                    .child(status(path.display().to_string(), true))
                    .child(hint("Shown to the calculator as a FAT32 USB stick. Its changes reach the folder when a program closes the drive, when you unplug it here, or when CEbox closes. Long names are shown as 8.3 names on the calculator."))
                    .child(row().child(button("usb-flush", "Save to the folder now").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.emulator.with(|machine| machine.flush_storage());
                            this.message = Some("Saved the calculator's changes to the folder".to_string());
                            cx.notify();
                        }),
                    ))),
            ),
            UsbDevice::Passthrough(device) => Some(
                card("Physical device")
                    .child(status(device.clone(), true))
                    .child(hint("The real device is handed to the calculator. Linux needs a udev rule that gives you access to it.")),
            ),
        }
    }
}

impl Focusable for UsbView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UsbView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<UsbView>) -> impl IntoElement {
        window.request_animation_frame();
        let chosen = cx.global::<Settings>().usb.clone();
        let current = kind_of(&chosen);
        let mut choices = row().flex_wrap();
        for (kind, label) in KINDS {
            let label = if matches!(kind, Kind::Disk | Kind::Folder | Kind::Physical) {
                format!("{label}\u{2026}")
            } else {
                label.to_string()
            };
            choices = choices.child(
                toggle_button(format!("usb-kind-{label}"), label, kind == current)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(kind, cx))),
            );
        }
        let mut root = div()
            .id("usb-view")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card("Plugged into the USB port")
                    .child(choices)
                    .child(hint("For the Ethernet adapter, disks and physical devices the calculator is the USB host, as usbdrvce programs expect.")),
            );
        if let Some(devices) = self.devices.clone() {
            let mut list = card("Pick a device on this computer");
            for (index, line) in devices.into_iter().enumerate() {
                let spec = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                list = list.child(button(format!("usb-device-{index}"), line).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.choose(UsbDevice::Passthrough(spec.clone()), cx)
                    }),
                ));
            }
            root = root.child(list);
        }
        root.children(self.details(&chosen, cx))
            .when_some(self.message.clone(), |root, message| {
                root.child(hint(message))
            })
    }
}

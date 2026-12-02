# USB

The **USB** tab plugs a device into the calculator's USB port. Pick one under **Plugged into the USB port**:

| Choice | What the calculator sees | Who is the USB host |
| --- | --- | --- |
| **Nothing** | An empty port | |
| **Ethernet adapter** | A CDC-ECM USB Ethernet adapter | The calculator |
| **Wi-Fi bridge** | The lwIP-CE ESP32 Wi-Fi bridge | The emulated bridge (the calculator is the USB device) |
| **Disk image** | A USB stick backed by an image file | The calculator |
| **Folder** | A FAT32 USB stick showing a folder on your computer | The calculator |
| **Physical device** | A real USB device plugged into your computer | The calculator |

Where the calculator is the USB host, it needs a program built on usbdrvce, such as lwIP-CE programs for the network or msddrvce and fatdrvce programs for storage.

The choice is saved in your [settings](settings.md) and plugged in again the next time CEbox starts. Picking another choice unplugs the current device first.

!!! note
    While a device is plugged in, sending files from the [Files](files.md) tab is refused, as on hardware. Pick **Nothing** to send files.

## Ethernet adapter

The calculator gets a USB Ethernet adapter connected to a network built into CEbox. lwIP-CE programs reach the internet through it with no root rights and no setup on your computer.

| Address | What it is |
| --- | --- |
| 10.0.2.15 | The calculator, given by DHCP |
| 10.0.2.2 | Your computer. Connections to it reach its localhost |
| 10.0.2.3 | The DNS server |

The built-in network answers DHCP, DNS and NTP and carries TCP and UDP. The card shows whether a program has set up the adapter yet. **Cable connected** plugs and unplugs the virtual cable, so you can test how a program handles a lost link.

See [Networking](../reference/networking.md) for how the NAT works, its limits, and how to bridge frames to your own network instead.

## Wi-Fi bridge

CEbox plays the ESP32 Wi-Fi bridge that lwIP-CE supports. The calculator is the USB device, sees one Wi-Fi network called `CEbox` and reaches the internet through the same built-in network as the Ethernet adapter. The bridge's crypto offload is emulated too, so TLS handshakes take seconds instead of minutes.

The card shows "Waiting for an lwIP-CE program" until a program joins the network, then "Joined the network CEbox".

## Disk image

Pick a raw disk image file. Writes go straight to the file. The image needs an MBR partition table, like a real USB stick, because msddrvce and fatdrvce expect one. You can make one on Linux with `sfdisk` and `mkfs.vfat`:

```sh
truncate -s 64M stick.img
echo 'type=c' | sfdisk stick.img
mkfs.vfat --offset 2048 stick.img
```

## Folder

Pick a folder on your computer. CEbox shows it to the calculator as a FAT32 USB stick. Long file names appear as 8.3 names on the calculator.

The calculator's changes reach the folder when:

- a program closes the drive,
- you unplug it on the USB tab (pick another choice),
- CEbox closes,
- or you click **Save to the folder now**.

## Physical device

Choose **Physical device** and CEbox lists the USB devices on your computer (hubs excluded) as `vendor:product  bus-port  name`. Click one to hand it to the calculator. CEbox remembers it by its bus and port. A high speed device is presented to the calculator as a full speed device.

On Linux you need permission to open the device. Add a udev rule that grants it to the logged-in user. For a device with vendor id `1307` and product id `0163`:

```text title="/etc/udev/rules.d/70-cebox.rules"
SUBSYSTEM=="usb", ATTR{idVendor}=="1307", ATTR{idProduct}=="0163", TAG+="uaccess"
```

Replace the vendor and product ids with those of your device, as shown in the list or by `lsusb`. Then reload the rules and plug the device in again:

```sh
sudo udevadm control --reload-rules
```

If the device cannot be opened, the USB tab shows the error and the choice is not saved.

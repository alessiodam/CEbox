# Networking

CEbox can plug a network device into the calculator's USB port so that lwIP-CE programs reach the network unchanged. You need no root, no TAP interface and no setup: a built-in NAT in safe Rust answers the calculator and makes ordinary socket calls on your computer.

## Two network devices

| Device | Name in `usb_attach` | What the calculator sees |
| --- | --- | --- |
| Ethernet adapter | `ethernet` | A USB CDC-ECM Ethernet adapter. The calculator is the USB host, as with lwIP-CE and usbdrvce |
| Wi-Fi bridge | `wifi` | The lwIP-CE ESP32 Wi-Fi bridge. The calculator is the USB device and the bridge is the host |

Both go through the same NAT, so everything below applies to both.

The Wi-Fi bridge speaks the bridge firmware 2.2.0 control protocol: profiles, scan, connect, events and service mode answers. Scans show one network, called `CEbox`, and joining it always works. The bridge also does the firmware's crypto offload on your computer, so TLS is fast: X25519, P-256, ECDSA P-256 and P-384 verification, RSA PKCS#1 and PSS verification, SHA-384 and SHA-512, and random bytes.

## Plugging one in

In a Lua test or script:

```lua
calc:usb_attach("ethernet")
calc:usb_attach("wifi", {aliases = {["192.168.84.1"] = "127.0.0.1"}})
```

Over JSON lines or MCP, with the [`usb_attach`](../protocol/tools.md#usb_attach) tool:

```json
{"command": "usb_attach", "arguments": {"device": "ethernet", "aliases": ["192.168.84.1=127.0.0.1"]}}
```

In the desktop app, pick **Ethernet adapter** or **Wi-Fi bridge** in the USB tab. See [USB devices](../desktop/usb.md).

`usb_detach` (tool) or `calc:usb_detach()` (Lua) unplugs it and stops the NAT. While a device is plugged in, sending files over the link is refused, as on hardware: the USB port is busy.

## The built-in NAT

The calculator lives on its own small network:

| Address | What it is |
| --- | --- |
| 10.0.2.15 | The calculator. DHCP hands it out with netmask 255.255.255.0 |
| 10.0.2.2 | The gateway, and your computer. A connection to 10.0.2.2 reaches 127.0.0.1 on your computer |
| 10.0.2.3 | The DNS server |

What the NAT does:

| Service | Behavior |
| --- | --- |
| DHCP | Answers on port 67 with 10.0.2.15, router 10.0.2.2, DNS 10.0.2.3 and NTP server 10.0.2.2 |
| ARP | Answers for 10.0.2.2 and 10.0.2.3 |
| DNS | Queries to 10.0.2.3 port 53 go to the first `nameserver` in `/etc/resolv.conf` on your computer. If there is none, DNS gets no answer |
| NTP | 10.0.2.2 port 123 answers from your computer's clock |
| TCP | Each connection the calculator opens is made with a host socket to the same address and port (10.0.2.2 becomes 127.0.0.1). A connection that cannot be made is answered with a reset |
| UDP | Each flow uses a host socket to the same address and port. Flows idle for 120 seconds are closed |
| ICMP | Echo requests (ping) to 10.0.2.2 and 10.0.2.3 are answered. Other hosts cannot be pinged, because that needs raw sockets |

Broadcast, multicast and unspecified destinations are not forwarded.

## Aliases

An alias sends traffic for one address on the calculator's side to another address on your computer. Use it when a program talks to a fixed address that you want to serve from localhost, for example a test server.

```text
192.168.84.1=127.0.0.1
```

With this alias, a TCP or UDP connection from the calculator to 192.168.84.1, on any port, goes to 127.0.0.1 on the same port. Both sides must be IPv4 addresses.

There are three places to set aliases:

| Where | Form |
| --- | --- |
| `CEBOX_ALIASES` environment variable | `GUEST=HOST` pairs separated by commas or spaces, at most 64. For example `CEBOX_ALIASES="192.168.84.1=127.0.0.1 10.9.9.9=127.0.0.1"` |
| `aliases` argument of the `usb_attach` tool | A list of `"guest=host"` strings, or one comma separated string |
| Lua `calc:usb_attach(device, {aliases = {...}})` | A table from guest to host, for example `{["192.168.84.1"] = "127.0.0.1"}` |

`CEBOX_ALIASES` applies to every `ethernet` and `wifi` attach made by `cebox test`, `cebox script`, `cebox serve` and `cebox mcp`. Aliases given to `usb_attach` are applied after it and win for the same guest address. A malformed `CEBOX_ALIASES` makes `usb_attach` fail with a message that names the variable.

## The UDP frame bridge

Some harnesses need layer 2: raw probes, sniffing, inbound connections or their own TAP interface. For those, `bridge` replaces the NAT. CEbox then sends every Ethernet frame the calculator sends as one UDP datagram to `host:port`, and hands every datagram it receives back to the calculator as one frame.

| Option | Meaning |
| --- | --- |
| `bridge` | `host:port` of the program on the other end, for example `127.0.0.1:9000` |
| `address` | Optional. `address/prefix`, for example `192.168.84.2/24`. CEbox then answers the calculator's DHCP requests itself with this lease, and does not forward them |
| `gateway` | Required with `address`: the router, also used as the DHCP server address |
| `dns` | Optional with `address`: the DNS server to hand out |

The prefix must be 1 to 30. `gateway` and `dns` without `address` are refused.

When the bridge starts it sends one empty datagram, so the other end learns CEbox's port. Empty datagrams that arrive are ignored.

```lua
calc:usb_attach("ethernet", {
  bridge = "127.0.0.1:9000",
  address = "192.168.84.2/24",
  gateway = "192.168.84.1",
  dns = "192.168.84.1",
})
```

```json
{"command": "usb_attach", "arguments": {"device": "wifi", "bridge": "127.0.0.1:9000", "address": "192.168.84.2/24", "gateway": "192.168.84.1"}}
```

Aliases do not apply to the bridge; it does no address translation at all. The crypto offload of the Wi-Fi bridge keeps working.

## Timing

Your computer's clock drives the NAT, while emulated time drives the calculator. A server's handshake timeout therefore runs in real time. Slow on-calculator crypto can outlast it, as it would on hardware. Run at normal speed or faster when a server is strict about timeouts.

## Limits

| Area | Limit |
| --- | --- |
| Ping | Only 10.0.2.2 and 10.0.2.3 answer |
| Inbound | No port forwarding. Servers on the calculator cannot be reached from your computer through the NAT. Use the UDP frame bridge for inbound traffic |
| Wi-Fi bridge speed | One packet per endpoint per 1 ms USB frame, about 64 KB/s |
| Wi-Fi bridge service mode | Reports a network name, password and address so the app works, but there is no access point, web page, log or capture behind it |
| TCP | A host connection must open within 10 seconds. Idle connections close after 600 seconds |
| DNS | Needs a `nameserver` line in `/etc/resolv.conf` |

Other USB devices (disk images, shared folders and physical passthrough) are described in [USB devices](../desktop/usb.md) and in the `usb_attach` entry of [Tools](../protocol/tools.md#usb_attach).

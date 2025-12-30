# Full-Controll-OS

> A UEFI-native experimental OS focused on direct hardware control, network bootstrapping, and early-boot networking using UEFI SNP + smoltcp — no firmware hand-holding, no PXE stack, no OS services.

---

## Overview

**Full-Controll-OS** is a bare-metal, UEFI-based operating environment written in Rust.  
It runs directly as a UEFI application and brings up networking entirely in firmware space using:

- UEFI **Simple Network Protocol (SNP)**
- **smoltcp** for a lightweight TCP/IP stack
- No OS kernel
- No BIOS interrupts
- No PXE dependency

The project is designed for **real hardware**, not just emulators.

---

## Features

- Native UEFI execution (`#![no_main]`)
- Direct access to **UEFI Simple Network Protocol**
- smoltcp Ethernet interface
- DHCPv4 client
- Works on **real hardware** (Intel / Realtek NICs)
- Robust link-up handling (hot-plug aware)
- Zero allocations in networking path
- Panic handler with **QR code output** for debugging
- Timestamped logging via UEFI Runtime Services

---

## Design Philosophy

- **Firmware-first**: Treat UEFI as a real execution environment, not a bootloader
- **Minimal abstractions**: Only what’s required to talk to hardware
- **Deterministic behavior**: Explicit SNP state handling
- **Real hardware correctness** over emulator convenience

---

## Architecture

```
UEFI Firmware
 ├── Runtime Services (Time, Logging)
 ├── Boot Services
 │    └── Simple Network Protocol (SNP)
 │         └── SnpDevice (smoltcp-uefi)
 │              └── smoltcp
 │                   └── DHCP / IP stack
 └── Full-Controll-OS
```

---

## Networking Details

### SNP Initialization Flow (Important)

Real hardware behaves differently than QEMU.

Correct sequence:

1. Locate SNP
2. Open SNP (exclusive)
3. start()
4. initialize()
5. Wait for link
   - Re-initialize SNP while polling if cable is unplugged
6. Set receive filters
7. Create SnpDevice
8. Start smoltcp polling loop

> On many real NICs, `media_present` is latched at initialize time.  
> If the cable is plugged in after initialization, the link will never come up unless SNP is re-initialized.

---

## Emulator vs Real Hardware


| Feature | QEMU | Real Hardware |
|------|------|---------------|
| SNP behavior | Idealized | Firmware-dependent |
| Link hot-plug | Works automatically | Requires re-init |
| Receive filters | Forgiving | Strict |
| Error reporting | Clean | Often INVALID_PARAMETER |


Full-Controll-OS is tested and validated on real machines.

---

## Building

### Requirements

- Rust (nightly recommended)
- `cargo`
- UEFI-capable system
- FAT32 EFI System Partition

### Build

```
cargo build --release
```

The resulting EFI binary will be in:

```
target/<triple>/release/full-controll-os.efi
```

---

## Running

1. Copy the EFI binary to your ESP:
<CODE>
/EFI/BOOT/BOOTX64.EFI
</CODE>
2. Boot via UEFI
3. Ensure a network cable is connected (or hot-plug supported)
4. Watch DHCP negotiation in real time

---

## Debugging

- Panic output includes **QR codes** for easy capture
- Timestamped logs using UEFI Runtime Services
- Detailed SNP mode dumps when errors occur

Example panic QR:

```
panic: SnpDevice creation failed: INVALID_PARAMETER
```

---

## Notable Lessons Learned

- SNP drivers differ wildly between vendors
- QEMU hides real-world firmware bugs
- Receive filters must be set **after link-up**
- SNP must sometimes be **shutdown + reinitialized** to detect cable insertion

---

## License

MIT

---

## Credits

- **UEFI Rust crate**
- **smoltcp**
- Firmware engineers who made this painful enough to be interesting

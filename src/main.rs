//#![no_std]
#![no_main]

use uefi::print;
use uefi::println;
use std::panic;
//use core::arch::asm;

use uefi::prelude::*;
use uefi::boot::{self};
use uefi::runtime::{Time, TimeCapabilities};
use uefi::proto::console::text::{Key, ScanCode};
use uefi::proto::network::snp::NetworkMode;
use uefi::proto::network::EfiMacAddr;

use qrcodegen::{QrCode, QrCodeEcc};

use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use smoltcp_uefi::convert;
use smoltcp::iface::{Interface, Config, SocketSet, SocketStorage, PollResult};
use smoltcp::socket::dhcpv4::{Socket as Dhcpv4Socket, Event as Dhcpv4Event};
use smoltcp::time::Instant;
use smoltcp::wire::{HardwareAddress};

use smoltcp_uefi::device::{SnpDevice, DEFAULT_MAX_PACKET};

/// Blocks until a key is pressed.  
/// Returns `Some(Key)` when a key is pressed, or `None` on error.
pub fn wait_for_keypress() -> Option<Key> {
    uefi::system::with_stdin(|stdin| {
        // Create an array with the key event we want to wait on
        let mut events = [stdin.wait_for_key_event().unwrap()];

        // Wait until a key event is signaled
        uefi::boot::wait_for_event(&mut events).ok();

        // Read and return the pressed key (if any)
        stdin.read_key().unwrap_or(None)
    })
}

/// Blocks until the user presses ESC (either printable 27 or ScanCode::ESCAPE)
pub fn wait_until_esc() {
    loop {
        if let Some(key) = wait_for_keypress() {
            match key {
                Key::Printable(c) => {
                    let code: u16 = c.into();
                    if code == 27 {
                        break; // ESC character pressed
                    }
                }
                Key::Special(ScanCode::ESCAPE) => break, // ESC scan code pressed
                _ => {}
            }
        }
    }
}


pub fn get_current_time() -> Result<(Time, TimeCapabilities), uefi::Error> {
    uefi::runtime::get_time_and_caps()
}

/// Logs a message with timestamp
fn log(msg: &str) {
    match get_current_time() {
        Ok((time, _)) => {
            print!(
                "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] ",
                time.year(),
                time.month(),
                time.day(),
                time.hour(),
                time.minute(),
                time.second()
            );
            println!("{}", msg);
        }
        Err(_) => {
            println!("[????-??-?? ??:??:??] {}", msg);
        }
    }
}

/// Logs a “Doing something... Done” message in a single line
fn log_action(msg: &str) {
    match get_current_time() {
        Ok((time, _)) => {
            print!(
                "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] ",
                time.year(),
                time.month(),
                time.day(),
                time.hour(),
                time.minute(),
                time.second()
            );
            print!("{}...", msg);
        }
        Err(_) => {
            print!("[????-??-?? ??:??:??] {}...", msg);
        }
    }
}
static TICKS_MS: AtomicU64 = AtomicU64::new(0);

fn now() -> Instant {
    Instant::from_millis(TICKS_MS.load(Ordering::Relaxed) as i64)
}

//for (idx, frame) in bt.frames().iter().enumerate() {
//    println!("frame {}: {:?}", idx, frame.ip());
//}


fn print_qr_ascii(code: &QrCode) {
    let border = 2;
    let size = code.size();

    for y in -border..(size + border) {
        for x in -border..(size + border) {
            let dark = if x >= 0 && y >= 0 && x < size && y < size {
                code.get_module(x, y)
            } else {
                false
            };

            if dark {
                print!("██");
            } else {
                print!("  ");
            }
        }
        println!();
    }
}

fn print_qr_string(text: &str) {
    match QrCode::encode_text(text, QrCodeEcc::Low) {
        Ok(code) => {
            //println!("\nQR Code size: {}×{} modules", code.size(), code.size());
            print_qr_ascii(&code);
        }
        Err(_) => {
            println!("Failed to generate QR code");
        }
    }
}

#[macro_export]
macro_rules! print_qr {
    ($($arg:tt)*) => {{
        let s = format!($($arg)*);
        print_qr_string(&s);
    }};
}

fn init_panic_handler() {
    panic::set_hook(Box::new(|info| {
        println!("\n===== PANIC OCCURRED =====");

        print_qr!("panic: {}", info);

        loop {
            core::hint::spin_loop();
        }
    }));
}


#[entry]
fn main() -> Status {
    log_action("Setting up panic handler");
    init_panic_handler();
    println!("Done");
    log_action("Initializing UEFI helpers");
    uefi::helpers::init().unwrap();
    println!("Done");
    // -------------------------------------------------------------------------
    // Disable watchdog
    // -------------------------------------------------------------------------
    log_action("Disabling watchdog timer");
        uefi::boot::set_watchdog_timer(
            0,       // timeout = 0 disables watchdog
            0x10000, // user‑defined code (≥ 0x10000)
            None     // no data string
        )
        .ok();
    println!("Done");

    // -------------------------------------------------------------------------
    // Locate SNP
    // -------------------------------------------------------------------------
    log_action("Locating SimpleNetwork protocol");

    let snp_handle = match boot::get_handle_for_protocol::<
        uefi::proto::network::snp::SimpleNetwork,
    >() {
        Ok(h) => {
            println!("Done");
            log("Found SNP handle");
            h
        }
        Err(_) => {
            println!("Failed");
            log("ERROR: No SNP handle found");
            print_qr!("{}","ERROR: No SNP handle found");
            wait_until_esc();
            return Status::SUCCESS;
        }
    };

    log_action("Opening SNP protocol");
    let snp = match boot::open_protocol_exclusive::<
        uefi::proto::network::snp::SimpleNetwork,
    >(snp_handle)
    {
        Ok(p) => {
            println!("Done");
            log("SNP protocol opened");
            p
        }
        Err(_) => {
            println!("Failed");
            log("ERROR: Failed to open SNP");
            print_qr!("ERROR: Failed to open SNP");
            wait_until_esc();
            return Status::SUCCESS;
        }
    };


    // -------------------------------------------------------------------------
    // Initialize SNP (state-aware)
    // -------------------------------------------------------------------------
    log_action("Getting SNP mode");
    let mode: &NetworkMode = snp.mode();
    println!("Done");

    log_action("Starting SNP device");
    match snp.start() {
        Ok(_) => println!("Done"),
        Err(e) if e.status() == Status::ALREADY_STARTED => println!("Already started"),
        Err(e) => {
            println!("Failed");
            log(&format!("SNP start failed: {:?}", e));
            print_qr!("{}",&format!("SNP start failed: {:?}", e));
            wait_until_esc();
            return Status::SUCCESS;
        }
    }

    let max_packet = mode.max_packet_size as usize;
    let receive_filter_mask = mode.receive_filter_mask as usize;

    log_action("Initializing SNP device");
    loop {
        match snp.initialize(max_packet, receive_filter_mask) {
            Ok(_) => {
                println!("Done");
                break;
            }
            Err(err) => {
                log(&format!("Initialize returned {:?}, retrying…", err));
                uefi::boot::stall(core::time::Duration::from_millis(200));
            }
        }
    }



    // -------------------------------------------------------------------------
    // MAC address
    // -------------------------------------------------------------------------
    log_action("Getting MAC address");
    let mac = convert::u2s_mac_address(&mode.current_address);
    println!("Done");

    log(&format!(
        "MAC address: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac.0[0], mac.0[1], mac.0[2], mac.0[3], mac.0[4], mac.0[5],
    ));

    // -------------------------------------------------------------------------
    // Wait for link (media present)
    // -------------------------------------------------------------------------
    log_action("Waiting for network link");
    loop {
        let mode = snp.mode();

        if mode.media_present.into() {
            break;
        }

        // Some firmware only updates link state on re-init
        snp.shutdown().ok();
        snp.initialize(0, 0).ok();

        uefi::boot::stall(core::time::Duration::from_millis(500));
        print!(".");
    }

    println!("Done");
    log("Network link is up");

    log("Network link is up");


    // -------------------------------------------------------------------------
    // smoltcp device + interface
    // -------------------------------------------------------------------------

    log_action("Setting receive filters for unicast + broadcast");

    match snp.receive_filters(
        uefi::proto::network::snp::ReceiveFlags::UNICAST
            | uefi::proto::network::snp::ReceiveFlags::BROADCAST,
        uefi::proto::network::snp::ReceiveFlags::empty(),
        false,
        Some(&[] as &[EfiMacAddr]), // now compiles
    ) {
        Ok(_) => println!("Done"),
        Err(e) => {
            println!("Receive filter setup failed");
            log(&format!("Receive filter failed: {:?}", e));
            // we continue anyway — not fatal
        }
    }
    
    log(&format!("receive_filter_mask = {:#x}", mode.receive_filter_mask));
    log(&format!("receive_filter_setting = {:#x}", mode.receive_filter_setting));

    log_action("Creating SNP device wrapper");
    let mut device: SnpDevice<'_, { DEFAULT_MAX_PACKET }> = match SnpDevice::new(&*snp) {
        Ok(dev) => dev,
        Err(e) => {
            println!("Failed");
            log(&format!("SnpDevice wrapper creation failed: {:?}", e));
            let mode = snp.mode();
            let link_status = if mode.media_present.into() { "true" } else { "false" };
            log(&format!(
                "SNP Mode: max_packet_size={}, receive_filter_mask={}, media_present={}",
                mode.max_packet_size, mode.receive_filter_mask, link_status
            ));
            //print_qr!("{}",&format!("SnpDevice wrapper creation failed: {:?} \nSNP Mode: max_packet_size={}, receive_filter_mask={}, media_present={}", e,mode.max_packet_size, mode.receive_filter_mask, link_status));
            // Debug SNP mode before creating device
            let mode = snp.mode();
            log("=== SNP Mode Debug ===");
            log(&format!("state: {:?}", mode.state));
            log(&format!("hw_address_size: {}", mode.hw_address_size));
            log(&format!("media_header_size: {}", mode.media_header_size));
            log(&format!("max_packet_size: {}", mode.max_packet_size));
            log(&format!("nv_ram_size: {}", mode.nv_ram_size));
            log(&format!("receive_filter_mask: {}", mode.receive_filter_mask));
            log(&format!("receive_filter_setting: {}", mode.receive_filter_setting));
            log(&format!("max_mcast_filter_count: {}", mode.max_mcast_filter_count));
            log(&format!("mcast_filter_count: {}", mode.mcast_filter_count));
            log(&format!("broadcast_address: {:02x?}", mode.broadcast_address.0[..mode.hw_address_size as usize].to_vec()));
            log(&format!("current_address: {:02x?}", mode.current_address.0[..mode.hw_address_size as usize].to_vec()));
            log(&format!("permanent_address: {:02x?}", mode.permanent_address.0[..mode.hw_address_size as usize].to_vec()));
            log(&format!("media_present: {}", link_status));
            log("======================");
            let msg = format!(
                "SnpDevice wrapper creation failed: {:?}\n\
                SNP Mode: max_packet_size={}, receive_filter_mask={}, media_present={}\n\
                === SNP Mode Debug ===\n\
                state: {:?}\n\
                hw_address_size: {}\n\
                media_header_size: {}\n\
                max_packet_size: {}\n\
                nv_ram_size: {}\n\
                receive_filter_mask: {}\n\
                receive_filter_setting: {}\n\
                max_mcast_filter_count: {}\n\
                mcast_filter_count: {}\n\
                broadcast_address: {:02x?}\n\
                current_address: {:02x?}\n\
                permanent_address: {:02x?}\n\
                media_present: {}\n\
                ======================",
                e,
                mode.max_packet_size,
                mode.receive_filter_mask,
                link_status,
                mode.state,
                mode.hw_address_size,
                mode.media_header_size,
                mode.max_packet_size,
                mode.nv_ram_size,
                mode.receive_filter_mask,
                mode.receive_filter_setting,
                mode.max_mcast_filter_count,
                mode.mcast_filter_count,
                &mode.broadcast_address.0[..mode.hw_address_size as usize],
                &mode.current_address.0[..mode.hw_address_size as usize],
                &mode.permanent_address.0[..mode.hw_address_size as usize],
                link_status,
            );
            print_qr!("{}", msg);
            wait_until_esc();
            return Status::SUCCESS;
        }
    };
    println!("Done");

    log_action("Creating smoltcp interface");
    let mut iface = Interface::new(
        Config::new(HardwareAddress::Ethernet(mac)),
        &mut device,
        now(),
    );
    println!("Done");

    // -------------------------------------------------------------------------
    // DHCP socket
    // -------------------------------------------------------------------------
    log_action("Creating socket storage");

    let mut socket_storage: [SocketStorage; 4] = [
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
    ];
    println!("Done");
    log_action("Creating sockets");
    let mut sockets = SocketSet::new(&mut socket_storage[..]);

    let dhcp_handle = sockets.add(Dhcpv4Socket::new());
    println!("Done");
    log("DHCPv4 socket added");

    // -------------------------------------------------------------------------
    // Poll loop using stall for timing
    // -------------------------------------------------------------------------
    log("Entering poll loop");

    let mut iterations: u64 = 0;

    loop {
        // Stall ~10ms (10_000 microseconds), then increment tick
        boot::stall(Duration::from_micros(10_000));
        TICKS_MS.fetch_add(10, Ordering::Relaxed);

        iterations += 1;

        match iface.poll(now(), &mut device, &mut sockets) {
            PollResult::None => {
                if iterations % 100 == 0 {
                    log(&format!(
                        "{} iterations, no activity (t={}ms)",
                        iterations,
                        TICKS_MS.load(Ordering::Relaxed)
                    ));
                }
            }
            PollResult::SocketStateChanged => {
                log(&format!(
                    "Socket state changed (t={}ms)",
                    TICKS_MS.load(Ordering::Relaxed)
                ));
            }
        }

        if let Some(evt) = sockets.get_mut::<Dhcpv4Socket>(dhcp_handle).poll() {
            match evt {
                Dhcpv4Event::Configured(cfg) => {
                    log("DHCP CONFIGURED!");
                    log(&format!("IP address: {}", cfg.address.address()));
                    log(&format!("Router: {:?}", cfg.router));
                    log(&format!("DNS servers: {:?}", cfg.dns_servers));
                    break;
                }
                other => {
                    log(&format!("DHCP Event: {:?}", other));
                }
            }
        }
    }

    log("DHCP complete, exiting");
    wait_until_esc();
    Status::SUCCESS
}

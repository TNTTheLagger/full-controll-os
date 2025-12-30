//#![no_std]
#![no_main]

use uefi::print;
use uefi::println;

//use core::panic::PanicInfo;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU64, Ordering};

use uefi::prelude::*;
use uefi::Event;
use uefi::boot::{self, EventType, TimerTrigger, Tpl};
use uefi::runtime::{Time, TimeCapabilities};

use smoltcp::iface::{Interface, Config, SocketSet, SocketStorage, PollResult};
use smoltcp::socket::dhcpv4::{Socket as Dhcpv4Socket, Event as Dhcpv4Event};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress};

use smoltcp_uefi::device::{SnpDevice, DEFAULT_MAX_PACKET};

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
fn log_action<F>(msg: &str, action: F)
where
    F: FnOnce(),
{
    match get_current_time() {
        Ok((time, _)) => {
            print!(
                "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}... ",
                time.year(),
                time.month(),
                time.day(),
                time.hour(),
                time.minute(),
                time.second(),
                msg
            );
        }
        Err(_) => {
            print!("[????-??-?? ??:??:??] {}... ", msg);
        }
    }

    action();

    println!("Done");
}

static TICKS_MS: AtomicU64 = AtomicU64::new(0);

extern "efiapi" fn timer_callback(
    _event: Event,
    _ctx: Option<NonNull<core::ffi::c_void>>,
) {
    TICKS_MS.fetch_add(10, Ordering::Relaxed);
}

fn now() -> Instant {
    Instant::from_millis(TICKS_MS.load(Ordering::Relaxed) as i64)
}

//#[panic_handler]
//fn panic(_: &PanicInfo) -> ! {
//    println!("!!! PANIC !!!");
//    loop {}
//}

#[entry]
fn main() -> Status {
    log_action("Initializing UEFI helpers", || {
        uefi::helpers::init().unwrap();
    });

    // -------------------------------------------------------------------------
    // Watchdog timer
    // -------------------------------------------------------------------------
    log_action("Disabling watchdog timer", || {
        unsafe {
            uefi::boot::set_watchdog_timer(
                0,       // timeout = 0 disables watchdog
                0x10000, // user‑defined code (≥ 0x10000)
                None     // no data string
            ).ok();
        }
    });

    log("=== UEFI smoltcp DHCP demo starting ===");
    
    // -------------------------------------------------------------------------
    // Timer
    // -------------------------------------------------------------------------
    log_action("Creating 10ms periodic timer", || {
        let timer_event = unsafe {
            boot::create_event(
                EventType::TIMER | EventType::NOTIFY_SIGNAL,
                Tpl::APPLICATION,
                Some(timer_callback),
                None,
            )
        }
        .unwrap();

        boot::set_timer(&timer_event, TimerTrigger::Periodic(10_000_000))
            .unwrap();
    });

    // -------------------------------------------------------------------------
    // Locate SNP
    // -------------------------------------------------------------------------
    log("Locating SimpleNetwork protocol");

    let snp_handle = match boot::get_handle_for_protocol::<
        uefi::proto::network::snp::SimpleNetwork,
    >() {
        Ok(h) => {
            log("Found SNP handle");
            h
        }
        Err(_) => {
            log("ERROR: No SNP handle found");
            return Status::SUCCESS;
        }
    };

    log("Opening SNP protocol");
    let snp = match boot::open_protocol_exclusive::<
        uefi::proto::network::snp::SimpleNetwork,
    >(snp_handle) {
        Ok(p) => {
            log("SNP protocol opened");
            p
        }
        Err(_) => {
            log("ERROR: Failed to open SNP");
            return Status::SUCCESS;
        }
    };

    // -------------------------------------------------------------------------
    // Initialize SNP
    // -------------------------------------------------------------------------
    log_action("Starting SNP device", || {
        snp.start().unwrap();
    });

    log_action("Initializing SNP device", || {
        snp.initialize(0, 0).unwrap();
    });

    let mode = snp.mode();
    let raw6 = mode.current_address.clone().into_ethernet_addr();
    let mac = EthernetAddress::from_bytes(&raw6);

    log(&format!(
        "MAC address: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        raw6[0], raw6[1], raw6[2], raw6[3], raw6[4], raw6[5],
    ));

    // -------------------------------------------------------------------------
    // smoltcp device + interface
    // -------------------------------------------------------------------------
    log_action("Creating SNP device wrapper", || {
        let _device: SnpDevice<'_, { DEFAULT_MAX_PACKET }> = SnpDevice::new(&*snp).unwrap();
    });

    log_action("Creating smoltcp interface", || {});

    let mut device: SnpDevice<'_, { DEFAULT_MAX_PACKET }> = SnpDevice::new(&*snp).unwrap();

    let mut iface = Interface::new(
        Config::new(HardwareAddress::Ethernet(mac)),
        &mut device,
        now(),
    );

    log("Interface created");

    // -------------------------------------------------------------------------
    // DHCP socket
    // -------------------------------------------------------------------------
    log_action("Creating socket storage", || {});

    let mut socket_storage: [SocketStorage; 4] = [
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
        SocketStorage::EMPTY,
    ];

    let mut sockets = SocketSet::new(&mut socket_storage[..]);

    let dhcp_handle = sockets.add(Dhcpv4Socket::new());
    log("DHCPv4 socket added");

    // -------------------------------------------------------------------------
    // Poll loop
    // -------------------------------------------------------------------------
    log("Entering poll loop");

    let mut iterations: u64 = 0;

    loop {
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

        if let Some(evt) = sockets
            .get_mut::<Dhcpv4Socket>(dhcp_handle)
            .poll()
        {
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

    Status::SUCCESS
}

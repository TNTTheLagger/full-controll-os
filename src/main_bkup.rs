#![no_std]
#![no_main]

use core::fmt::Write;
use uefi::prelude::*;
use uefi::print;
use uefi::println;
use uefi::proto::console::text::{Key, ScanCode};
use uefi::runtime::{Time, TimeCapabilities};

// Minimal panic handler (required with `#![no_std]`)
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

/// Query current firmware time/date.
/// Returns `(Time, TimeCapabilities)` on success,
/// or a UEFI error if it fails.
pub fn get_current_time() -> Result<(Time, TimeCapabilities), uefi::Error> {
    uefi::runtime::get_time_and_caps()
}

/// Blocks until a key is available in UEFI stdin, then returns it.
///
/// This uses the `wait_for_key_event()` event and `uefi::boot::wait_for_event()`
/// to wait until the firmware signals a keystroke is ready. :contentReference[oaicite:1]{index=1}
pub fn wait_for_key() -> Option<Key> {
    uefi::system::with_stdin(|stdin| {
        let mut events = unsafe { [stdin.wait_for_key_event().unwrap()] };
        uefi::boot::wait_for_event(&mut events).unwrap();

        stdin.read_key().unwrap()
    })
}

#[entry]
fn main() -> Status {
    // Initialize helpers (panic handler + print/println)
    uefi::helpers::init().unwrap();

    // Get and print current time
    match get_current_time() {
        Ok((time, _caps)) => {
            print!(
                "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] ",
                time.year(),
                time.month(),
                time.day(),
                time.hour(),
                time.minute(),
                time.second()
            );
        }
        Err(err) => {
            println!("Failed to get time: {:?}", err);
        }
    }

    print!("Disabling watchdog timer...");
    unsafe {
        uefi::boot::set_watchdog_timer(
            0,       // timeout = 0 disables watchdog
            0x10000, // user‑defined code (≥ 0x10000)
            None     // no data string
        ).ok();
    }
    println!("Done");

    println!("Please type something (ESC to finish):");

    let mut buffer: heapless::Vec<u16, 256> = heapless::Vec::new();

    loop {
        if let Some(k) = wait_for_key() {
            match k {
                Key::Printable(c) => {
                    let code: u16 = c.into();
                    if code == 27 {
                        break;
                    }
                    if code < 0x80 {
                        print!("{}", code as u8 as char);
                        buffer.push(code).ok();
                    }
                }
                Key::Special(ScanCode::ESCAPE) => break,
                _ => {}
            }
        }
    }

    println!("\nYou typed:");
    for &code in buffer.iter() {
        if code < 0x80 {
            print!("{}", code as u8 as char);
        }
    }
    println!("");

    Status::SUCCESS
}

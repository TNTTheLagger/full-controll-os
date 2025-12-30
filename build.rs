use std::process::Command;
use std::env;

fn main() {
    let target = env::var("TARGET").unwrap_or_default();

    println!("[build.rs] Target: {}", target);

    if target != "x86_64-unknown-uefi" {
        println!("[build.rs] Non-UEFI target, skipping image creation");
        return;
    }

    let status = Command::new("bash")
        .arg("make_usb_image.sh")
        .status()
        .expect("[build.rs] Failed to spawn make_usb_image.sh");

    if !status.success() {
        panic!("[build.rs] make_usb_image.sh failed");
    }

    println!("[build.rs] UEFI image build completed successfully");
}

#!/bin/bash

# ==========================================================
# UEFI USB Image Builder (non-root, logged, safe)
# ==========================================================

set -Eeuo pipefail

LOG_PREFIX="[make_usb_image]"
IMG="usb.img"
SIZE_MB=64
EFI_SRC="target/x86_64-unknown-uefi/debug/full-controll-os.efi"

log() {
    echo "$LOG_PREFIX $*"
}

fail() {
    echo "$LOG_PREFIX ERROR: $*" >&2
    exit 1
}

trap 'fail "Unexpected failure on line $LINENO"' ERR

log "Starting UEFI image build"

# ----------------------------------------------------------
# Dependency checks
# ----------------------------------------------------------
for tool in dd mkfs.vfat mmd mcopy; do
    command -v "$tool" >/dev/null 2>&1 || fail "Missing required tool: $tool"
done

# ----------------------------------------------------------
# Input validation
# ----------------------------------------------------------
[ -f "$EFI_SRC" ] || fail "EFI binary not found: $EFI_SRC"

if [ ! -s "$EFI_SRC" ]; then
    fail "EFI binary exists but is empty"
fi

log "EFI binary found: $EFI_SRC"

# ----------------------------------------------------------
# Create image
# ----------------------------------------------------------
log "Creating ${SIZE_MB}MB disk image: $IMG"
rm -f "$IMG"

dd if=/dev/zero of="$IMG" bs=1M count="$SIZE_MB" status=none \
    || fail "Failed to create disk image"

# ----------------------------------------------------------
# Format FAT32
# ----------------------------------------------------------
log "Formatting image as FAT32"
mkfs.vfat -F 32 "$IMG" >/dev/null \
    || fail "mkfs.vfat failed"

# ----------------------------------------------------------
# Directory layout
# ----------------------------------------------------------
log "Creating EFI directory structure"
mmd -i "$IMG" ::/EFI        || fail "Failed to create /EFI"
mmd -i "$IMG" ::/EFI/BOOT  || fail "Failed to create /EFI/BOOT"

# ----------------------------------------------------------
# Copy EFI loader
# ----------------------------------------------------------
log "Copying EFI loader → /EFI/BOOT/BOOTX64.EFI"
mcopy -i "$IMG" "$EFI_SRC" ::/EFI/BOOT/BOOTX64.EFI \
    || fail "Failed to copy EFI loader"

# ----------------------------------------------------------
# Verification
# ----------------------------------------------------------
log "Verifying image contents"
if ! mdir -i "$IMG" ::/EFI/BOOT/BOOTX64.EFI >/dev/null 2>&1; then
    fail "Verification failed: BOOTX64.EFI not accessible in image"
fi

log "SUCCESS: Bootable UEFI image created: $IMG"

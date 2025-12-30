echo "Writing efi img to usb (/dev/sde/)"
sudo dd if=./usb.img of=/dev/sde bs=4M status=progress oflag=sync
echo "Ejecting usb (/dev/sde/)"
sudo udisksctl power-off -b /dev/sde 
echo "Done!"
# Third-party software in Aditech BootMaker

## GNU GRUB 2.12 (GPL-3.0-or-later)
The multi-ISO menu writes `EFI\BOOT\BOOTX64.EFI` to the USB drive. That file is GNU GRUB 2.12
(Ubuntu package grub-efi-amd64-bin 2.12-1ubuntu7.3), a separate program that BootMaker only copies;
it is not linked into BootMaker. Source code: https://www.gnu.org/software/grub/ and
https://launchpad.net/ubuntu/+source/grub2/2.12-1ubuntu7.3 . Build command: see assets/grub/README.md.

## Rust crates
eframe/egui (MIT/Apache-2.0), serde, serde_json, sha2, base64, ureq, rustls, rfd, image, chrono, windows-sys (MIT/Apache-2.0).

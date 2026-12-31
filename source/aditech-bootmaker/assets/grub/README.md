BOOTX64.EFI is GNU GRUB 2.12 (Ubuntu package grub-efi-amd64-bin 2.12-1ubuntu7.3), GPL-3.0-or-later.
Source: https://www.gnu.org/software/grub/ and https://launchpad.net/ubuntu/+source/grub2
Built with:
  grub-mkimage -O x86_64-efi -c early.cfg -p /aditech -o BOOTX64.EFI part_gpt part_msdos fat exfat ntfs chain search search_label search_fs_file configfile normal echo all_video gfxterm font reboot halt efi_gop efi_uga test sleep
It is a separate program that Aditech BootMaker copies to the USB drive; it is not linked into BootMaker.

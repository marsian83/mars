disk=$DISK_LINUX
fs=${FS:-ext4}
loader=${LOADER:-grub}
free_gib=${FREE_GIB:-0}
fill_mib=${FILL_MIB:-1024}
esp_mib=600

sector=$(blockdev --getss "$disk")
per_mib=$((1048576 / sector))
total_mib=$(mib_of_disk "$disk")
root_mib=$((total_mib - 2 - esp_mib - free_gib * 1024))

wipefs --all --quiet "$disk"
sfdisk --quiet --label gpt "$disk" <<EOF
start=$per_mib, size=$((esp_mib * per_mib)), type=$ESP_TYPE, name="EFI System Partition"
size=$((root_mib * per_mib)), type=$LINUX_TYPE, name="root"
EOF
settle "$disk"

esp=$(part "$disk" 1)
root=$(part "$disk" 2)
mkfs.fat -F 32 -n ESP "$esp" >/dev/null
case "$fs" in
    ext4) mkfs.ext4 -q -L root "$root" ;;
    btrfs) mkfs.btrfs -q -L root "$root" ;;
    *) echo "FS must be ext4 or btrfs, not $fs" >&2; exit 2 ;;
esac
esp_uuid=$(blkid -o value -s UUID "$esp")
root_uuid=$(blkid -o value -s UUID "$root")

esp_contents() {
    case "$loader" in
        grub)
            place_standin "$1" EFI/otherlinux/shimx64.efi "$STANDIN_OTHERLINUX"
            place_standin "$1" EFI/otherlinux/grubx64.efi "$STANDIN_OTHERLINUX"
            place_standin "$1" EFI/BOOT/BOOTX64.EFI "$STANDIN_OTHERLINUX"
            printf 'search --no-floppy --fs-uuid --set=dev %s\nset prefix=($dev)/boot/grub2\nconfigfile $prefix/grub.cfg\n' \
                "$root_uuid" >"$1/EFI/otherlinux/grub.cfg"
            ;;
        systemd-boot)
            place_standin "$1" EFI/systemd/systemd-bootx64.efi "$STANDIN_OTHERLINUX"
            place_standin "$1" EFI/BOOT/BOOTX64.EFI "$STANDIN_OTHERLINUX"
            mkdir -p "$1/loader/entries"
            printf 'timeout 3\n' >"$1/loader/loader.conf"
            printf 'title Other Linux\nlinux /vmlinuz\noptions root=UUID=%s rw\n' "$root_uuid" >"$1/loader/entries/other.conf"
            ;;
        *) echo "LOADER must be grub or systemd-boot, not $loader" >&2; exit 2 ;;
    esac
}
with_mounted "$esp" vfat rw esp_contents

system_files() {
    mkdir -p "$1/etc" "$1/boot/grub2" "$1/home/alice"
    printf 'NAME="Other Linux"\nID=otherlinux\nPRETTY_NAME="Other Linux 1"\nVERSION_ID=1\n' >"$1/etc/os-release"
    printf 'UUID=%s / %s defaults 0 1\nUUID=%s /boot/efi vfat umask=0077 0 2\n/swapfile none swap defaults 0 0\n' \
        "$root_uuid" "$fs" "$esp_uuid" >"$1/etc/fstab"
    echo "a file Alice keeps" >"$1/home/alice/notes.txt"
    fill_tree "$1" "$fill_mib"
}

ext4_contents() {
    system_files "$1"
    fallocate -l 256M "$1/swapfile"
    chmod 600 "$1/swapfile"
    mkswap -q "$1/swapfile"
    write_manifest "$1"
}

btrfs_contents() {
    btrfs -q subvolume create "$1/@"
    btrfs -q subvolume create "$1/@home"
    btrfs filesystem mkswapfile --size 256M "$1/@/swapfile" >/dev/null
    system_files "$1/@"
    btrfs -q subvolume snapshot -r "$1/@" "$1/@-snapshot"
    write_manifest "$1"
}

case "$fs" in
    ext4) with_mounted "$root" ext4 rw ext4_contents ;;
    btrfs) with_mounted "$root" btrfs rw,compress=zstd btrfs_contents ;;
esac

case "$loader" in
    grub) seed_entry "$disk" 1 "Other Linux" '\EFI\otherlinux\shimx64.efi' ;;
    systemd-boot) seed_entry "$disk" 1 "Linux Boot Manager" '\EFI\systemd\systemd-bootx64.efi' ;;
esac

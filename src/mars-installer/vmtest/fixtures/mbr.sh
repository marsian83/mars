disk=$DISK_MBR

wipefs --all --quiet "$disk"
sfdisk --quiet --label dos "$disk" <<EOF
start=1MiB, size=20GiB, type=7, bootable
size=10GiB, type=83
EOF
settle "$disk"

ntfs=$(part "$disk" 1)
linux=$(part "$disk" 2)
mkntfs --quick --label Windows "$ntfs" >/dev/null
mkfs.ext4 -q -L data "$linux"

contents() {
    fill_tree "$1" 256
    write_manifest "$1"
}
with_mounted "$ntfs" ntfs-3g rw contents
with_mounted "$linux" ext4 rw contents

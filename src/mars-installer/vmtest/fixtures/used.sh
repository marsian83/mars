target=$DISK_TARGET
other=$DISK_OTHER
for tool in mdadm pvcreate cryptsetup; do
    command -v "$tool" >/dev/null || { echo "the live system has no $tool; the used-disk fixture needs it" >&2; exit 3; }
done

wipefs --all --quiet "$target" "$other"
sfdisk --quiet --label gpt "$target" <<EOF
size=512MiB, type=$ESP_TYPE, name="EFI System Partition"
size=4GiB, type=A19D880F-05FC-4D3B-A006-743F0F84911E, name="raid"
size=4GiB, type=E6D6D379-F507-44C2-A23C-238F2A3DF928, name="lvm"
size=4GiB, type=CA7D7CCB-63ED-4C53-861C-1742536059CC, name="crypt"
size=2GiB, type=$SWAP_TYPE, name="swap"
size=8GiB, type=$LINUX_TYPE, name="root"
EOF
sfdisk --quiet --label gpt "$other" <<EOF
size=4GiB, type=A19D880F-05FC-4D3B-A006-743F0F84911E, name="raid"
size=4GiB, type=E6D6D379-F507-44C2-A23C-238F2A3DF928, name="lvm"
EOF
settle "$target"
settle "$other"

mkfs.fat -F 32 -n ESP "$(part "$target" 1)" >/dev/null
mdadm --create /dev/md/vmtest --run --quiet --metadata=1.2 --level=1 --raid-devices=2 \
    --homehost=any "$(part "$target" 2)" "$(part "$other" 1)"
mkfs.ext4 -q -L raid /dev/md/vmtest
mdadm --stop /dev/md/vmtest
pvcreate -q "$(part "$target" 3)" "$(part "$other" 2)"
vgcreate -q vmtestvg "$(part "$target" 3)" "$(part "$other" 2)"
lvcreate -q -y -L 6G -n data vmtestvg
mkfs.ext4 -q /dev/vmtestvg/data
vgchange -q -a n vmtestvg
printf 'old-passphrase' | cryptsetup luksFormat -q --type luks2 --pbkdf pbkdf2 --pbkdf-force-iterations 1000 \
    "$(part "$target" 4)" -
mkswap -q -L swap "$(part "$target" 5)"
mkfs.ext4 -q -L root "$(part "$target" 6)"

root_contents() {
    mkdir -p "$1/etc" "$1/home/alice"
    printf 'NAME="Other Linux"\nID=otherlinux\nPRETTY_NAME="Other Linux 1"\n' >"$1/etc/os-release"
    fill_tree "$1/home/alice" 128
    write_manifest "$1"
}
with_mounted "$(part "$target" 6)" ext4 rw root_contents

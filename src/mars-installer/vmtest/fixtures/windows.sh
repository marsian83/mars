disk=$DISK_WINDOWS
esp_mib=${ESP_MIB:-100}
recovery_mib=750
free_gib=${FREE_GIB:-0}
fill_mib=${FILL_MIB:-512}

sector=$(blockdev --getss "$disk")
per_mib=$((1048576 / sector))
total_mib=$(mib_of_disk "$disk")
windows_mib=$((total_mib - 2 - esp_mib - 16 - recovery_mib - free_gib * 1024))
recovery_start=$(((total_mib - 1 - recovery_mib) * per_mib))

wipefs --all --quiet "$disk"
sfdisk --quiet --label gpt "$disk" <<EOF
start=$per_mib, size=$((esp_mib * per_mib)), type=$ESP_TYPE, name="EFI system partition"
size=$((16 * per_mib)), type=$MSR_TYPE, name="Microsoft reserved partition"
size=$((windows_mib * per_mib)), type=$BASIC_DATA_TYPE, name="Basic data partition"
start=$recovery_start, size=$((recovery_mib * per_mib)), type=$RECOVERY_TYPE, attrs="RequiredPartition GUID:63"
EOF
settle "$disk"

esp=$(part "$disk" 1)
windows=$(part "$disk" 3)
recovery=$(part "$disk" 4)

mkfs.fat -F 32 -n SYSTEM "$esp" >/dev/null
mkntfs --quick --label Windows "$windows" >/dev/null
mkntfs --quick --label Recovery "$recovery" >/dev/null

esp_contents() {
    place_standin "$1" EFI/Microsoft/Boot/bootmgfw.efi "$STANDIN_WINDOWS"
    place_standin "$1" EFI/Boot/bootx64.efi "$STANDIN_WINDOWS"
    mkdir -p "$1/EFI/Microsoft/Boot/en-US" "$1/EFI/Microsoft/Recovery" "$1/EFI/Microsoft/Boot/Fonts"
    head -c 32768 /dev/urandom >"$1/EFI/Microsoft/Boot/BCD"
    head -c 65536 /dev/urandom >"$1/EFI/Microsoft/Boot/en-US/bootmgfw.efi.mui"
    head -c 32768 /dev/urandom >"$1/EFI/Microsoft/Recovery/BCD"
    if [ "${ESP_FILL:-0}" = 1 ]; then
        local avail_mib
        avail_mib=$(($(df --output=avail -B1M "$1" | tail -n 1)))
        head -c "$(((avail_mib - 6) * 1024 * 1024))" /dev/urandom >"$1/EFI/Microsoft/Boot/Fonts/filler.ttf"
    fi
}
with_mounted "$esp" vfat rw esp_contents

windows_contents() {
    mkdir -p "$1/Windows/System32/config" "$1/Users/alice/Documents" "$1/Program Files"
    head -c 4194304 /dev/urandom >"$1/Windows/System32/config/SYSTEM"
    echo "a file Alice keeps" >"$1/Users/alice/Documents/notes.txt"
    fill_tree "$1" "$fill_mib"
    if [ "${HIBERNATED:-0}" = 1 ]; then
        { printf 'HIBR'; head -c 4194300 /dev/zero; } >"$1/hiberfil.sys"
    fi
    write_manifest "$1"
}
with_mounted "$windows" ntfs-3g rw windows_contents

recovery_contents() {
    mkdir -p "$1/Recovery/WindowsRE"
    head -c 16777216 /dev/urandom >"$1/Recovery/WindowsRE/Winre.wim"
    write_manifest "$1"
}
with_mounted "$recovery" ntfs-3g rw recovery_contents

if [ "${BITLOCKER:-0}" = 1 ]; then
    mark_bitlocker "$windows"
fi
if [ "${ESP_BROKEN_FAT:-0}" = 1 ]; then
    break_fat_copy "$esp"
fi

seed_entry "$disk" 1 "Windows Boot Manager" '\EFI\Microsoft\Boot\bootmgfw.efi'

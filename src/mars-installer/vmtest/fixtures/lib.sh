ESP_TYPE=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
MSR_TYPE=E3C9E316-0B5C-4DB8-817D-F92DF00215AE
BASIC_DATA_TYPE=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7
RECOVERY_TYPE=DE94BBA4-06D1-4D40-A16A-BFD50179D6AC
LINUX_TYPE=0FC63DAF-8483-4772-8E79-3D69D8477DE4
SWAP_TYPE=0657FD6D-A4AB-43C4-84E5-0933C84B4F4F
MANIFEST=vmtest-manifest.sha256

part() {
    case "$1" in
        *[0-9]) printf '%sp%s\n' "$1" "$2" ;;
        *) printf '%s%s\n' "$1" "$2" ;;
    esac
}

settle() {
    udevadm settle
    blockdev --rereadpt "$1" 2>/dev/null || true
    udevadm settle
}

mib_of_disk() {
    echo $(($(blockdev --getsize64 "$1") / 1024 / 1024))
}

fill_tree() {
    local root=$1 mib=$2 folder file left size
    left=$mib
    file=0
    while [ "$left" -gt 0 ]; do
        folder="$root/$(printf 'data/%02d' $((file % 16)))"
        mkdir -p "$folder"
        size=$((left < 64 ? left : 64))
        head -c "$((size * 1024 * 1024))" /dev/urandom >"$folder/$(printf 'file-%05d.bin' "$file")"
        left=$((left - size))
        file=$((file + 1))
    done
}

write_manifest() {
    local root=$1
    (cd "$root" && find . -type f ! -name "$MANIFEST" ! -name 'hiberfil.sys' ! -name 'swapfile' -print0 |
        sort -z | xargs -0 -r sha256sum >"$MANIFEST")
}

with_mounted() {
    local node=$1 type=$2 options=$3
    shift 3
    local dir
    dir=$(mktemp -d)
    mount -t "$type" -o "$options" "$node" "$dir"
    "$@" "$dir"
    sync
    umount "$dir"
    rmdir "$dir"
}

place_standin() {
    local esp=$1 path=$2 standin=$3
    install -D -m 0644 "$standin" "$esp/$path"
}

seed_entry() {
    local disk=$1 number=$2 label=$3 loader=$4
    efibootmgr --quiet --create --disk "$disk" --part "$number" --label "$label" --loader "$loader"
}

break_fat_copy() {
    python3 -I - "$1" <<'PY'
import struct
import sys

with open(sys.argv[1], "r+b") as esp:
    boot = esp.read(512)
    sector = struct.unpack_from("<H", boot, 11)[0]
    reserved = struct.unpack_from("<H", boot, 14)[0]
    fat_sectors = struct.unpack_from("<I", boot, 36)[0]
    second_fat = (reserved + fat_sectors) * sector
    esp.seek(second_fat + 4 * 200)
    esp.write(struct.pack("<I", 0x0FFFFFF7))
PY
}

mark_bitlocker() {
    python3 -I - "$1" <<'PY'
import struct
import sys

METADATA_AT = 32 * 1024 * 1024
with open(sys.argv[1], "r+b") as volume:
    volume.seek(3)
    volume.write(b"-FVE-FS-")
    volume.seek(176)
    volume.write(struct.pack("<QQQ", METADATA_AT, METADATA_AT + 65536, METADATA_AT + 131072))
    for at in (METADATA_AT, METADATA_AT + 65536, METADATA_AT + 131072):
        volume.seek(at)
        volume.write(b"-FVE-FS-" + struct.pack("<HH", 64, 2))
PY
}

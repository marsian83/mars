use crate::matrix::Bus;
use crate::matrix::DiskSpec;

const MIB: u64 = 1024 * 1024;
const STICK_ROOM_MIB: u64 = 512;
const SECTOR_BYTES: u32 = 512;
const FILE_COPY: &str = "copy";

pub(crate) struct StickRecipe {
    pub(crate) name: &'static str,
    pub(crate) disk: DiskSpec,
    pub(crate) script: String,
    pub(crate) input: Vec<u8>,
}

pub(crate) fn stick_disk(name: &str, iso_bytes: u64) -> DiskSpec {
    let mib = iso_bytes.div_ceil(MIB) + STICK_ROOM_MIB;
    DiskSpec {
        name: name.to_owned(),
        size: format!("{mib}M"),
        bus: Bus::Usb,
        logical_sector: SECTOR_BYTES,
        physical_sector: SECTOR_BYTES,
    }
}

pub(crate) fn file_copy_stick(iso_bytes: u64) -> StickRecipe {
    let disk = stick_disk(FILE_COPY, iso_bytes);
    let script = format!(
        r#"stick=${variable}
medium=$(findmnt -no SOURCE /run/archiso/bootmnt)
label=$(blkid -p -s LABEL -o value "$medium")
[ -n "$label" ]
printf 'label: dos\nstart=1MiB, type=c, bootable\n' | sfdisk --quiet --wipe always "$stick"
udevadm settle
part=$(lsblk -lnpo PATH,PARTN "$stick" | awk '$2 == 1 {{ print $1 }}')
mkfs.fat -F 32 -n "$label" "$part" >/dev/null
mnt=$(mktemp -d)
mount -t vfat "$part" "$mnt"
cp -r /run/archiso/bootmnt/. "$mnt/"
sync
diff -r -q /run/archiso/bootmnt "$mnt"
umount "$mnt"
"#,
        variable = disk.variable(),
    );
    StickRecipe {
        name: FILE_COPY,
        disk,
        script,
        input: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_holds_the_iso_with_room_to_spare() {
        let disk = stick_disk("ventoy", 3 * 1024 * MIB + 1);
        assert_eq!(disk.size, "3585M");
        assert_eq!(disk.bus, Bus::Usb);
        assert_eq!(disk.variable(), "DISK_VENTOY");
    }

    #[test]
    fn the_file_copy_is_fat32_labelled_as_the_iso_and_checked() {
        let recipe = file_copy_stick(4096);
        assert!(recipe.script.starts_with("stick=$DISK_COPY\n"));
        assert!(recipe.script.contains("type=c, bootable"));
        assert!(
            recipe
                .script
                .contains("mkfs.fat -F 32 -n \"$label\" \"$part\"")
        );
        assert!(
            recipe
                .script
                .contains("diff -r -q /run/archiso/bootmnt \"$mnt\"")
        );
        assert!(recipe.input.is_empty());
    }
}

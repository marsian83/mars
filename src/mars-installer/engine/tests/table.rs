#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::fs::File;
use std::fs::OpenOptions;
use std::io::Seek;
use std::io::SeekFrom;
use std::io::Write;
use std::process::Command;
use std::process::Stdio;

use mars_installd::table::GptCopy;
use mars_installd::table::GptDamage;
use mars_installd::table::HeaderFault;
use mars_installd::table::TableKind;
use mars_installd::table::read_table;
use tempfile::NamedTempFile;

const MIB: u64 = 1024 * 1024;
const DISK_BYTES: u64 = 64 * MIB;
const SECTOR: u64 = 512;

fn disk_with(script: &str) -> NamedTempFile {
    disk_with_sectors(script, SECTOR)
}

fn disk_with_sectors(script: &str, sector: u64) -> NamedTempFile {
    let image = NamedTempFile::new().unwrap();
    image.as_file().set_len(DISK_BYTES).unwrap();
    let mut sfdisk = Command::new("sfdisk")
        .args([
            "--quiet",
            "--no-reread",
            "--no-tell-kernel",
            "--sector-size",
        ])
        .arg(sector.to_string())
        .arg(image.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    sfdisk
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    assert!(sfdisk.wait().unwrap().success());
    image
}

const TWO_PARTITIONS: &str = "label: gpt
label-id: 0b8c1c3e-4a5f-4b7a-9d6e-2f1a3b4c5d6e
start=2048, size=20480, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=mars-efi, uuid=11111111-2222-4333-8444-555555555555
start=22528, size=40960, type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name=mars-installing, attrs=63
";

fn table_of(image: &NamedTempFile) -> mars_installd::table::PartitionTable {
    read_table(&mut File::open(image.path()).unwrap(), SECTOR, DISK_BYTES).unwrap()
}

fn overwrite(image: &NamedTempFile, offset: u64, bytes: &[u8]) {
    let mut file = OpenOptions::new().write(true).open(image.path()).unwrap();
    file.seek(SeekFrom::Start(offset)).unwrap();
    file.write_all(bytes).unwrap();
}

#[test]
fn reads_what_sfdisk_wrote() {
    let image = disk_with(TWO_PARTITIONS);
    let TableKind::Gpt(gpt) = table_of(&image).kind else {
        panic!("not a clean GPT")
    };
    assert_eq!(
        gpt.disk_guid.to_string(),
        "0b8c1c3e-4a5f-4b7a-9d6e-2f1a3b4c5d6e"
    );
    assert_eq!(gpt.entries.len(), 2);
    let esp = &gpt.entries[0];
    assert_eq!(
        esp.type_guid.to_string(),
        "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
    );
    assert_eq!(
        esp.unique_guid.to_string(),
        "11111111-2222-4333-8444-555555555555"
    );
    assert_eq!((esp.first_lba, esp.last_lba), (2048, 22527));
    assert_eq!(esp.name, "mars-efi");
    let root = &gpt.entries[1];
    assert_eq!((root.number, root.name.as_str()), (2, "mars-installing"));
    assert_eq!(root.attributes, 1 << 63);
}

#[test]
fn a_blank_disk_has_no_table() {
    let image = NamedTempFile::new().unwrap();
    image.as_file().set_len(DISK_BYTES).unwrap();
    assert_eq!(table_of(&image).kind, TableKind::Nothing);
}

#[test]
fn an_mbr_disk_is_named_as_such() {
    let image = disk_with("label: dos\nstart=2048, size=40960, type=83\n");
    assert!(
        matches!(&table_of(&image).kind, TableKind::Mbr(entries) if entries[0].first_lba == 2048 && entries[0].sectors == 40960)
    );
}

#[test]
fn a_damaged_backup_header_is_damage() {
    let image = disk_with(TWO_PARTITIONS);
    overwrite(&image, DISK_BYTES - SECTOR + 40, &[0xff]);
    assert!(matches!(
        table_of(&image).kind,
        TableKind::DamagedGpt(GptDamage::BadHeader { .. })
    ));
}

#[test]
fn a_changed_primary_entry_is_damage() {
    let image = disk_with(TWO_PARTITIONS);
    overwrite(&image, 2 * SECTOR + 60, b"x");
    assert!(matches!(
        table_of(&image).kind,
        TableKind::DamagedGpt(GptDamage::BadEntries { .. })
    ));
}

#[test]
fn a_hybrid_mbr_still_gives_its_gpt_marked_hybrid() {
    let image = disk_with(TWO_PARTITIONS);
    overwrite(
        &image,
        446 + 16,
        &[
            0, 0, 0, 0, 0x07, 0, 0, 0, 0x00, 0x08, 0, 0, 0x00, 0x50, 0, 0,
        ],
    );
    let TableKind::Gpt(gpt) = table_of(&image).kind else {
        panic!("the GPT was dropped")
    };
    assert!(gpt.hybrid_mbr);
    assert_eq!(gpt.entries.len(), 2);
}

#[test]
fn a_filesystem_written_over_the_whole_disk_is_no_table() {
    let image = NamedTempFile::new().unwrap();
    image.as_file().set_len(DISK_BYTES).unwrap();
    let mut boot_sector = vec![0x90; 512];
    boot_sector[..3].copy_from_slice(&[0xeb, 0x76, 0x90]);
    boot_sector[3..11].copy_from_slice(b"EXFAT   ");
    boot_sector[510..512].copy_from_slice(&[0x55, 0xaa]);
    overwrite(&image, 0, &boot_sector);
    assert_eq!(table_of(&image).kind, TableKind::Nothing);
}

#[test]
fn an_mbr_disk_with_a_stale_gpt_backup_is_read_as_mbr() {
    let image = disk_with(TWO_PARTITIONS);
    let stale_backup = std::fs::read(image.path()).unwrap()
        [usize::try_from(DISK_BYTES - SECTOR).unwrap()..]
        .to_vec();
    let mbr = disk_with("label: dos\nstart=2048, size=40960, type=83\n");
    overwrite(&mbr, DISK_BYTES - SECTOR, &stale_backup);
    assert!(matches!(table_of(&mbr).kind, TableKind::Mbr(_)));
}

#[test]
fn any_change_to_the_table_changes_its_hash() {
    let first = disk_with(TWO_PARTITIONS);
    let second = disk_with(&TWO_PARTITIONS.replace("name=mars-installing", "name=mars-root"));
    assert_eq!(table_of(&first).sha256, table_of(&first).sha256);
    assert_ne!(table_of(&first).sha256, table_of(&second).sha256);
}

#[test]
fn reads_a_table_with_4096_byte_sectors() {
    let script = "label: gpt\nstart=256, size=5120, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B\n";
    let image = disk_with_sectors(script, 4096);
    let table = read_table(&mut File::open(image.path()).unwrap(), 4096, DISK_BYTES).unwrap();
    let TableKind::Gpt(gpt) = table.kind else {
        panic!("not a clean GPT")
    };
    assert_eq!(
        (gpt.entries[0].first_lba, gpt.entries[0].last_lba),
        (256, 5375)
    );
}

#[test]
fn a_valid_header_pointing_its_entries_past_the_disk_is_damage() {
    let image = disk_with(TWO_PARTITIONS);
    let mut header = std::fs::read(image.path()).unwrap()[512..1024].to_vec();
    header[72..80].copy_from_slice(&(u64::MAX - 1).to_le_bytes());
    header[16..20].fill(0);
    let crc = crc32fast::hash(&header[..92]);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    overwrite(&image, 512, &header);
    assert_eq!(
        table_of(&image).kind,
        TableKind::DamagedGpt(GptDamage::BadHeader {
            copy: GptCopy::Primary,
            why: HeaderFault::EntryArray
        })
    );
}

#[test]
fn a_device_smaller_than_its_edges_or_with_an_odd_sector_is_an_error() {
    let image = NamedTempFile::new().unwrap();
    image.as_file().set_len(4096).unwrap();
    assert!(read_table(&mut File::open(image.path()).unwrap(), SECTOR, 4096).is_err());
    let image = disk_with(TWO_PARTITIONS);
    for sector in [0, 520] {
        assert!(read_table(&mut File::open(image.path()).unwrap(), sector, DISK_BYTES).is_err());
    }
}

#[test]
fn a_signature_written_near_the_start_changes_the_hash() {
    let image = disk_with(TWO_PARTITIONS);
    let before = table_of(&image).sha256;
    overwrite(&image, 64 * 1024, b"_BHRfS_M");
    assert_ne!(before, table_of(&image).sha256);
}

fn with_primary_header(image: &NamedTempFile, change: impl Fn(&mut [u8])) {
    let mut header = std::fs::read(image.path()).unwrap()[512..1024].to_vec();
    change(&mut header);
    header[16..20].fill(0);
    let crc = crc32fast::hash(&header[..92]);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    overwrite(image, 512, &header);
}

fn primary_fault(change: impl Fn(&mut [u8])) -> TableKind {
    let image = disk_with(TWO_PARTITIONS);
    with_primary_header(&image, change);
    table_of(&image).kind
}

fn header_fault(why: HeaderFault) -> TableKind {
    TableKind::DamagedGpt(GptDamage::BadHeader {
        copy: GptCopy::Primary,
        why,
    })
}

#[test]
fn impossible_entry_arrays_are_damage() {
    let small_entries =
        primary_fault(|header| header[84..88].copy_from_slice(&64_u32.to_le_bytes()));
    assert_eq!(small_entries, header_fault(HeaderFault::EntryArray));
    let odd_entries =
        primary_fault(|header| header[84..88].copy_from_slice(&132_u32.to_le_bytes()));
    assert_eq!(odd_entries, header_fault(HeaderFault::EntryArray));
    let huge_array =
        primary_fault(|header| header[80..84].copy_from_slice(&100_000_u32.to_le_bytes()));
    assert_eq!(huge_array, header_fault(HeaderFault::EntryArray));
}

#[test]
fn a_usable_area_past_the_disk_is_damage() {
    let past_end = primary_fault(|header| header[48..56].copy_from_slice(&u64::MAX.to_le_bytes()));
    assert_eq!(past_end, header_fault(HeaderFault::UsableArea));
}

#[test]
fn overlapping_partitions_are_damage() {
    let script = "label: gpt\nstart=2048, size=20480, type=L\nstart=30000, size=20480, type=L\n";
    let image = disk_with(script);
    let raw = std::fs::read(image.path()).unwrap();
    let mut second = raw[1024 + 128..1024 + 256].to_vec();
    second[32..40].copy_from_slice(&10_000_u64.to_le_bytes());
    let mut entries = raw[1024..1024 + 128 * 128].to_vec();
    entries[128..256].copy_from_slice(&second);
    let entries_crc = crc32fast::hash(&entries);
    overwrite(&image, 1024, &entries);
    let backup_entries_at = DISK_BYTES - SECTOR - 128 * 128;
    overwrite(&image, backup_entries_at, &entries);
    with_primary_header(&image, |header| {
        header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    });
    let mut backup = std::fs::read(image.path()).unwrap()
        [usize::try_from(DISK_BYTES - SECTOR).unwrap()..]
        .to_vec();
    backup[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    backup[16..20].fill(0);
    let crc = crc32fast::hash(&backup[..92]);
    backup[16..20].copy_from_slice(&crc.to_le_bytes());
    overwrite(&image, DISK_BYTES - SECTOR, &backup);
    assert_eq!(
        table_of(&image).kind,
        TableKind::DamagedGpt(GptDamage::Overlap {
            first: 1,
            second: 2
        })
    );
}

#[test]
fn copies_that_disagree_are_damage() {
    let changed = primary_fault(|header| header[56] ^= 1);
    assert_eq!(changed, TableKind::DamagedGpt(GptDamage::CopiesDiffer));
}

#[test]
fn a_gpt_without_its_protective_mbr_is_no_table_as_the_kernel_reads_it() {
    let image = disk_with(TWO_PARTITIONS);
    overwrite(&image, 510, &[0, 0]);
    assert_eq!(table_of(&image).kind, TableKind::Nothing);
}

#[test]
fn a_protective_mbr_whose_headers_are_unreadable_is_damage_not_mbr() {
    let image = disk_with(TWO_PARTITIONS);
    overwrite(&image, 512, &[0; 8]);
    overwrite(&image, DISK_BYTES - SECTOR, &[0; 8]);
    assert_eq!(
        table_of(&image).kind,
        TableKind::DamagedGpt(GptDamage::NoHeader)
    );
}

#[test]
fn a_grown_disk_with_its_backup_left_behind_is_damage() {
    let image = disk_with(TWO_PARTITIONS);
    image.as_file().set_len(DISK_BYTES + 8 * MIB).unwrap();
    let table = read_table(
        &mut File::open(image.path()).unwrap(),
        SECTOR,
        DISK_BYTES + 8 * MIB,
    )
    .unwrap();
    assert!(matches!(
        table.kind,
        TableKind::DamagedGpt(GptDamage::BadHeader {
            copy: GptCopy::Backup,
            ..
        })
    ));
}

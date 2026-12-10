const MARKER_PREFIX: &str = "MARS-VMTEST standin";
const DOS_HEADER_BYTES: usize = 0x40;
const NEW_HEADER_OFFSET_AT: usize = 0x3c;
const HEADERS_BYTES: usize = 0x200;
const FILE_ALIGNMENT: usize = 0x200;
const SECTION_ALIGNMENT: usize = 0x1000;
const TEXT_RVA: u32 = 0x1000;
const OPTIONAL_HEADER_BYTES: u16 = 240;
const MACHINE_X86_64: u16 = 0x8664;
const EXECUTABLE_LARGE_ADDRESS_AWARE: u16 = 0x0022;
const PE32_PLUS: u16 = 0x020b;
const IMAGE_BASE: u64 = 0x1_4000_0000;
const SUBSYSTEM_EFI_APPLICATION: u16 = 10;
const NX_COMPATIBLE: u16 = 0x0100;
const STACK_AND_HEAP_RESERVE: u64 = 0x10_0000;
const STACK_AND_HEAP_COMMIT: u64 = 0x1000;
const DATA_DIRECTORIES: u32 = 16;
const CODE_READ_EXECUTE: u32 = 0x6000_0020;
const MESSAGE_AT: usize = 24;
const PRINT_THEN_HANG: [u8; 20] = [
    0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x4a, 0x40, 0x48, 0x8d, 0x15, 0x09, 0x00, 0x00, 0x00, 0xff,
    0x51, 0x08, 0xeb, 0xfe,
];

pub(crate) fn marker(name: &str) -> String {
    format!("{MARKER_PREFIX} {name}")
}

pub(crate) fn standin(name: &str) -> Vec<u8> {
    let text = text_section(&marker(name));
    let raw_bytes = text.len().next_multiple_of(FILE_ALIGNMENT);
    let mut image = Vec::with_capacity(HEADERS_BYTES + raw_bytes);
    image.extend_from_slice(b"MZ");
    image.resize(NEW_HEADER_OFFSET_AT, 0);
    put_u32(&mut image, small(DOS_HEADER_BYTES));
    image.extend_from_slice(b"PE\0\0");
    coff_header(&mut image);
    optional_header(&mut image, text.len(), raw_bytes);
    section_header(&mut image, text.len(), raw_bytes);
    image.resize(HEADERS_BYTES, 0);
    image.extend_from_slice(&text);
    image.resize(HEADERS_BYTES + raw_bytes, 0);
    image
}

fn text_section(marker: &str) -> Vec<u8> {
    let mut text = PRINT_THEN_HANG.to_vec();
    text.resize(MESSAGE_AT, 0);
    let message = format!("\r\n{marker}\r\n");
    for unit in message.encode_utf16().chain([0]) {
        text.extend_from_slice(&unit.to_le_bytes());
    }
    text
}

fn coff_header(image: &mut Vec<u8>) {
    put_u16(image, MACHINE_X86_64);
    put_u16(image, 1);
    put_u32(image, 0);
    put_u32(image, 0);
    put_u32(image, 0);
    put_u16(image, OPTIONAL_HEADER_BYTES);
    put_u16(image, EXECUTABLE_LARGE_ADDRESS_AWARE);
}

fn optional_header(image: &mut Vec<u8>, text_bytes: usize, raw_bytes: usize) {
    put_u16(image, PE32_PLUS);
    image.extend_from_slice(&[0, 0]);
    put_u32(image, small(raw_bytes));
    put_u32(image, 0);
    put_u32(image, 0);
    put_u32(image, TEXT_RVA);
    put_u32(image, TEXT_RVA);
    put_u64(image, IMAGE_BASE);
    put_u32(image, small(SECTION_ALIGNMENT));
    put_u32(image, small(FILE_ALIGNMENT));
    for _ in 0..6 {
        put_u16(image, 0);
    }
    put_u32(image, 0);
    put_u32(
        image,
        TEXT_RVA + small(text_bytes.next_multiple_of(SECTION_ALIGNMENT)),
    );
    put_u32(image, small(HEADERS_BYTES));
    put_u32(image, 0);
    put_u16(image, SUBSYSTEM_EFI_APPLICATION);
    put_u16(image, NX_COMPATIBLE);
    put_u64(image, STACK_AND_HEAP_RESERVE);
    put_u64(image, STACK_AND_HEAP_COMMIT);
    put_u64(image, STACK_AND_HEAP_RESERVE);
    put_u64(image, STACK_AND_HEAP_COMMIT);
    put_u32(image, 0);
    put_u32(image, DATA_DIRECTORIES);
    for _ in 0..DATA_DIRECTORIES {
        put_u64(image, 0);
    }
}

fn section_header(image: &mut Vec<u8>, text_bytes: usize, raw_bytes: usize) {
    image.extend_from_slice(b".text\0\0\0");
    put_u32(image, small(text_bytes));
    put_u32(image, TEXT_RVA);
    put_u32(image, small(raw_bytes));
    put_u32(image, small(HEADERS_BYTES));
    put_u32(image, 0);
    put_u32(image, 0);
    put_u16(image, 0);
    put_u16(image, 0);
    put_u32(image, CODE_READ_EXECUTE);
}

fn small(bytes: usize) -> u32 {
    u32::try_from(bytes).expect("a stand-in is a few hundred bytes")
}

fn put_u16(image: &mut Vec<u8>, value: u16) {
    image.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(image: &mut Vec<u8>, value: u32) {
    image.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(image: &mut Vec<u8>, value: u64) {
    image.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(image: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([image[at], image[at + 1]])
    }

    #[test]
    fn the_standin_is_a_pe32_plus_efi_application_with_its_marker() {
        let image = standin("windows");
        assert_eq!(&image[..2], b"MZ");
        assert_eq!(&image[DOS_HEADER_BYTES..DOS_HEADER_BYTES + 4], b"PE\0\0");
        let optional = DOS_HEADER_BYTES + 4 + 20;
        assert_eq!(u16_at(&image, optional), PE32_PLUS);
        assert_eq!(u16_at(&image, optional + 68), SUBSYSTEM_EFI_APPLICATION);
        let section = optional + usize::from(OPTIONAL_HEADER_BYTES);
        assert_eq!(&image[section..section + 5], b".text");
        assert!(section + 40 <= HEADERS_BYTES);
        assert!(image.len().is_multiple_of(FILE_ALIGNMENT));
        let wide: Vec<u8> = marker("windows")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(
            image
                .windows(wide.len())
                .any(|window| window == wide.as_slice())
        );
    }

    #[test]
    fn the_code_points_its_message_load_at_the_message() {
        let image = standin("x");
        let code = HEADERS_BYTES;
        let displacement = i32::from_le_bytes(image[code + 11..code + 15].try_into().unwrap());
        let after_load = 15;
        assert_eq!(
            after_load + usize::try_from(displacement).unwrap(),
            MESSAGE_AT
        );
        assert_eq!(
            &image[code + MESSAGE_AT..code + MESSAGE_AT + 4],
            &[b'\r', 0, b'\n', 0]
        );
    }
}

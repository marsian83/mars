const MAGIC_WITH_KEY_TABLE: u32 = 0x0756_4429;
const RECORD_HEADER_BYTES: usize = 60;
const SECTION: u8 = 0;
const TEXT: u8 = 1;
const INT32: u8 = 2;
const SECTION_END: u8 = 8;
const KEYS: [&str; 5] = ["appinfo", "common", "type", "icon", "appid"];
const HEADER_BYTES: usize = 16;
const RECORDS_END_BYTES: usize = 4;

fn key(name: &str) -> [u8; 4] {
    let index = KEYS
        .iter()
        .position(|known| *known == name)
        .expect("a key of the table");
    u32::try_from(index)
        .expect("the key table is five long")
        .to_le_bytes()
}

fn text_value(name: &str, value: &str) -> Vec<u8> {
    let mut bytes = vec![TEXT];
    bytes.extend(key(name));
    bytes.extend(value.as_bytes());
    bytes.push(0);
    bytes
}

fn record(app_id: u32, kind: &str, icon: &str) -> Vec<u8> {
    let mut values = vec![SECTION];
    values.extend(key("appinfo"));
    values.push(INT32);
    values.extend(key("appid"));
    values.extend(app_id.to_le_bytes());
    values.push(SECTION);
    values.extend(key("common"));
    values.extend(text_value("type", kind));
    values.extend(text_value("icon", icon));
    values.extend([SECTION_END, SECTION_END, SECTION_END]);
    let size = u32::try_from(RECORD_HEADER_BYTES + values.len()).expect("a record of a few apps");
    let mut bytes = app_id.to_le_bytes().to_vec();
    bytes.extend(size.to_le_bytes());
    bytes.extend([0; RECORD_HEADER_BYTES]);
    bytes.extend(values);
    bytes
}

#[must_use]
pub fn encoded(apps: &[(u32, &str, &str)]) -> Vec<u8> {
    let records: Vec<u8> = apps
        .iter()
        .flat_map(|(app_id, kind, icon)| record(*app_id, kind, icon))
        .collect();
    let table_at = u64::try_from(HEADER_BYTES + records.len() + RECORDS_END_BYTES)
        .expect("a file of a few apps");
    let mut bytes = MAGIC_WITH_KEY_TABLE.to_le_bytes().to_vec();
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(table_at.to_le_bytes());
    bytes.extend(records);
    bytes.extend(0_u32.to_le_bytes());
    bytes.extend(
        u32::try_from(KEYS.len())
            .expect("the key table is five long")
            .to_le_bytes(),
    );
    for name in KEYS {
        bytes.extend(name.as_bytes());
        bytes.push(0);
    }
    bytes
}

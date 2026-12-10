use qrcodegen::QrCode;
use qrcodegen::QrCodeEcc;

const QUIET_MODULES: i32 = 2;

#[must_use]
pub(crate) fn qr_rows(text: &str) -> Vec<String> {
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Low) else {
        return Vec::new();
    };
    let light = |x: i32, y: i32| !code.get_module(x, y);
    let first = -QUIET_MODULES;
    let last = code.size() + QUIET_MODULES;
    (first..last)
        .step_by(2)
        .map(|top| {
            (first..last)
                .map(|x| match (light(x, top), light(x, top + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "hvnrjfeb-dkcultgi-rbnvhcdf-ltjeuigk-fdhcvnbr-kgtliejd-bvncfhrd-uitkljge";

    #[test]
    fn a_recovery_key_fits_beside_its_text_on_an_80_by_24_screen() {
        let rows = qr_rows(KEY);
        assert_eq!(rows.len(), 19);
        assert!(rows.iter().all(|row| row.chars().count() == 37));
        assert!(rows[0].chars().all(|module| module == '█'));
    }
}

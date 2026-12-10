use serde::Serialize;

#[must_use]
pub(crate) fn wire_name(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => panic!("wire_name is only called on enums whose variants serialize as plain names"),
    }
}

#[cfg(test)]
mod tests {
    use mars_install_proto::Step;

    use super::*;

    #[test]
    fn a_plain_variant_is_named_as_on_the_wire() {
        assert_eq!(wire_name(&Step::WriteImage), "write_image");
    }
}

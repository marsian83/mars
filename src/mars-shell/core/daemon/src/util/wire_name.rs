use std::fmt;

use serde::Serialize;
use serde::de::{DeserializeOwned, IntoDeserializer, value};
use serde_json::Value;

pub fn write_name(named: &impl Serialize, out: &mut fmt::Formatter<'_>) -> fmt::Result {
    match serde_json::to_value(named) {
        Ok(Value::String(name)) => out.write_str(&name),
        _ => Err(fmt::Error),
    }
}

pub fn parse_name<T: DeserializeOwned>(name: &str) -> Result<T, value::Error> {
    T::deserialize(name.into_deserializer())
}

#[macro_export]
macro_rules! named_on_the_wire {
    ($($named:ty),+ $(,)?) => {$(
        impl std::fmt::Display for $named {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                $crate::util::wire_name::write_name(self, out)
            }
        }

        impl std::str::FromStr for $named {
            type Err = serde::de::value::Error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                $crate::util::wire_name::parse_name(text)
            }
        }
    )+};
}

pub use named_on_the_wire;

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Shade {
        Light,
        DarkGrey,
    }

    named_on_the_wire!(Shade);

    #[test]
    fn a_name_is_the_one_serde_writes_and_reads_back() {
        assert_eq!(Shade::DarkGrey.to_string(), "dark_grey");
        assert_eq!("light".parse::<Shade>().ok(), Some(Shade::Light));
        assert!("Light".parse::<Shade>().is_err());
    }
}

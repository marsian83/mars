// Copyright (c) 2026 Anton Hvornum (MIT License)

use std::fs;

use crate::scan::SystemView;

const CPU_FLAGS_FIELD: &str = "flags";
const AES_FLAG: &str = "aes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuksCipher {
    AesXts,
    Adiantum,
}

impl LuksCipher {
    #[must_use]
    pub fn for_cpu(cpuinfo: &str) -> Self {
        let every_cpu_has_aes = cpuinfo
            .lines()
            .filter_map(|line| line.split_once(':'))
            .filter(|(field, _)| field.trim() == CPU_FLAGS_FIELD)
            .all(|(_, flags)| flags.split_whitespace().any(|flag| flag == AES_FLAG));
        if every_cpu_has_aes {
            Self::AesXts
        } else {
            Self::Adiantum
        }
    }

    #[must_use]
    pub fn of_this_machine(system: &SystemView) -> Self {
        fs::read_to_string(system.proc.join("cpuinfo"))
            .map_or(Self::AesXts, |cpuinfo| Self::for_cpu(&cpuinfo))
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::AesXts => "aes-xts-plain64",
            Self::Adiantum => "xchacha12,aes-adiantum-plain64",
        }
    }

    #[must_use]
    pub fn key_bits(self) -> u32 {
        match self {
            Self::AesXts => 512,
            Self::Adiantum => 256,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    First,
    Second,
}

impl Slot {
    pub(super) fn other(self) -> Slot {
        match self {
            Slot::First => Slot::Second,
            Slot::Second => Slot::First,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Slot::First => "a",
            Slot::Second => "b",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Front,
    Effects(Slot),
    Hear,
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Direction::Output => "output",
            Direction::Input => "input",
        }
    }

    pub(super) fn instance(self, part: Part) -> String {
        let name = self.name();
        match part {
            Part::Front => name.to_string(),
            Part::Effects(slot) => format!("{name}-{}", slot.suffix()),
            Part::Hear => format!("{name}-hear"),
        }
    }

    pub(super) fn node(self, part: Part) -> String {
        format!("mars-sound.{}", self.instance(part))
    }

    pub(super) fn effects_name(self) -> String {
        format!("mars-sound.{}.effects", self.name())
    }

    pub(super) fn unit(self, part: Part) -> String {
        format!("mars-sound-chain@{}.service", self.instance(part))
    }
}

#[must_use]
pub(crate) fn microphone_units() -> [String; 4] {
    [
        Part::Front,
        Part::Effects(Slot::First),
        Part::Effects(Slot::Second),
        Part::Hear,
    ]
    .map(|part| Direction::Input.unit(part))
}

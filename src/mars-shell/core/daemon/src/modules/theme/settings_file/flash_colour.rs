#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlashColour {
    #[default]
    Yellow,
    White,
    Orange,
    Green,
    Blue,
    Pink,
}

impl FlashColour {
    pub const ALL: [FlashColour; 6] = [
        FlashColour::Yellow,
        FlashColour::White,
        FlashColour::Orange,
        FlashColour::Green,
        FlashColour::Blue,
        FlashColour::Pink,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            FlashColour::Yellow => "yellow",
            FlashColour::White => "white",
            FlashColour::Orange => "orange",
            FlashColour::Green => "green",
            FlashColour::Blue => "blue",
            FlashColour::Pink => "pink",
        }
    }

    #[must_use]
    pub fn named(name: &str) -> Option<FlashColour> {
        FlashColour::ALL
            .into_iter()
            .find(|colour| colour.name() == name)
    }
}

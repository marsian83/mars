pub(super) struct Group {
    pub id: &'static str,
    pub title: &'static str,
}

pub(super) const GROUPS: [Group; 9] = [
    Group {
        id: "smileys-emotion",
        title: "Smileys & Emotion",
    },
    Group {
        id: "people-body",
        title: "People & Body",
    },
    Group {
        id: "animals-nature",
        title: "Animals & Nature",
    },
    Group {
        id: "food-drink",
        title: "Food & Drink",
    },
    Group {
        id: "travel-places",
        title: "Travel & Places",
    },
    Group {
        id: "activities",
        title: "Activities",
    },
    Group {
        id: "objects",
        title: "Objects",
    },
    Group {
        id: "symbols",
        title: "Symbols",
    },
    Group {
        id: "flags",
        title: "Flags",
    },
];

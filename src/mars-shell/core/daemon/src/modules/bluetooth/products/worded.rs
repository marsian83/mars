use super::catalogue::Category;

const PHRASES: &[(&str, Category)] = &[
    ("neckband", Category::Neckband),
    ("neck band", Category::Neckband),
    ("buds wireless", Category::Neckband),
    ("bullets wireless", Category::Neckband),
    ("true wireless", Category::Earbuds),
    ("tws", Category::Earbuds),
    ("earbud", Category::Earbuds),
    ("in ear", Category::Earbuds),
    ("airdopes", Category::Earbuds),
    ("open ear", Category::OpenEar),
    ("open earbuds", Category::OpenEar),
    ("air pods max", Category::Headphones),
    ("buds max", Category::Headphones),
    ("band box", Category::Speaker),
    ("bone conduction", Category::OpenEar),
    ("headset", Category::Headset),
    ("headphone", Category::Headphones),
    ("headphones", Category::Headphones),
    ("over ear", Category::Headphones),
    ("on ear", Category::Headphones),
    ("hearing aid", Category::HearingAids),
    ("hearing aids", Category::HearingAids),
    ("soundbar", Category::Soundbar),
    ("sound bar", Category::Soundbar),
    ("speakerphone", Category::Speakerphone),
    ("speaker", Category::Speaker),
    ("speakers", Category::Speaker),
    ("boom", Category::Speaker),
    ("boombox", Category::Speaker),
    ("partybox", Category::Speaker),
    ("party box", Category::Speaker),
    ("car kit", Category::Car),
    ("carplay", Category::Car),
    ("android auto", Category::Car),
    ("watch", Category::Watch),
    ("smartwatch", Category::Watch),
    ("band", Category::Band),
    ("smart ring", Category::Ring),
    ("galaxy ring", Category::Ring),
    ("oura ring", Category::Ring),
    ("tag", Category::Tracker),
    ("smarttag", Category::Tracker),
    ("tracker", Category::Tracker),
    ("finder", Category::Tracker),
    ("controller", Category::Controller),
    ("gamepad", Category::Controller),
    ("joystick", Category::Controller),
    ("joy con", Category::Controller),
    ("keyboard", Category::Keyboard),
    ("keys", Category::Keyboard),
    ("mouse", Category::Mouse),
    ("trackball", Category::Mouse),
    ("trackpad", Category::Trackpad),
    ("touchpad", Category::Trackpad),
    ("stylus", Category::Stylus),
    ("pencil", Category::Stylus),
    ("pen", Category::Stylus),
    ("iphone", Category::Phone),
    ("ipad", Category::Tablet),
    ("tablet", Category::Tablet),
    ("tab", Category::Tablet),
    ("macbook", Category::Computer),
    ("laptop", Category::Computer),
    ("tv", Category::Display),
    ("projector", Category::Display),
    ("printer", Category::Printer),
    ("laserjet", Category::Printer),
    ("deskjet", Category::Printer),
    ("officejet", Category::Printer),
    ("camera", Category::Camera),
    ("gopro", Category::Camera),
];

const ENDINGS: &[(&str, Category)] = &[("buds", Category::Earbuds), ("pods", Category::Earbuds)];

#[must_use]
pub(crate) fn worded(name: &str) -> Option<Category> {
    let as_written = words(&name.to_lowercase());
    let words = words(name);
    let phrase = PHRASES
        .iter()
        .filter(|(phrase, _)| holds(&words, phrase) || holds(&as_written, phrase))
        .max_by_key(|(phrase, _)| phrase.split(' ').count())
        .map(|(_, category)| *category);
    phrase.or_else(|| {
        ENDINGS
            .iter()
            .find(|(ending, _)| words.iter().any(|word| word.ends_with(ending)))
            .map(|(_, category)| *category)
    })
}

fn holds(words: &[String], phrase: &str) -> bool {
    let wanted: Vec<&str> = phrase.split(' ').collect();
    words.windows(wanted.len()).any(|run| run == wanted)
}

fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut before = ' ';
    for letter in name.chars() {
        let starts_word = before.is_lowercase() && letter.is_uppercase();
        if starts_word || !letter.is_alphabetic() {
            words.push(String::new());
        }
        if letter.is_alphabetic()
            && let Some(word) = words.last_mut()
        {
            word.extend(letter.to_lowercase());
        }
        before = letter;
    }
    words.retain(|word| !word.is_empty());
    words
}

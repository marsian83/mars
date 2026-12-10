use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassphraseStrength {
    pub score: u8,
    pub weak: bool,
    pub feedback: Vec<StrengthFeedback>,
    pub untypable: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrengthFeedback {
    SameAsLogin,
    StraightRowsOfKeys,
    ShortKeyboardPatterns,
    RepeatsLikeAaa,
    RepeatsLikeAbcabc,
    Top10Password,
    Top100Password,
    CommonPassword,
    SimilarToCommonPassword,
    SequencesLikeAbc,
    RecentYears,
    WordByItself,
    Dates,
    NamesByThemselves,
    CommonNames,
    UseAFewWords,
    NoNeedForSymbols,
    AddAnotherWord,
    CapitalsDontHelp,
    AllCapitalsDontHelp,
    ReversedWordsDontHelp,
    PredictableSubstitutions,
    LongerKeyboardPattern,
    AvoidRepeats,
    AvoidSequences,
    AvoidRecentYears,
    AvoidYearsAboutYou,
    AvoidDatesAboutYou,
}

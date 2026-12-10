use mars_install_proto::StrengthFeedback;
use zxcvbn::feedback::Suggestion;
use zxcvbn::feedback::Warning;

pub(super) struct Estimate {
    pub(super) score: u8,
    pub(super) feedback: Vec<StrengthFeedback>,
}

pub(super) fn estimate(passphrase: &str, user_inputs: &[&str]) -> Estimate {
    let entropy = zxcvbn::zxcvbn(passphrase, user_inputs);
    let mut feedback = Vec::new();
    if let Some(found) = entropy.feedback() {
        feedback.extend(found.warning().map(warning_code));
        feedback.extend(found.suggestions().iter().copied().map(suggestion_code));
    }
    Estimate {
        score: u8::from(entropy.score()),
        feedback,
    }
}

fn warning_code(warning: Warning) -> StrengthFeedback {
    match warning {
        Warning::StraightRowsOfKeysAreEasyToGuess => StrengthFeedback::StraightRowsOfKeys,
        Warning::ShortKeyboardPatternsAreEasyToGuess => StrengthFeedback::ShortKeyboardPatterns,
        Warning::RepeatsLikeAaaAreEasyToGuess => StrengthFeedback::RepeatsLikeAaa,
        Warning::RepeatsLikeAbcAbcAreOnlySlightlyHarderToGuess => {
            StrengthFeedback::RepeatsLikeAbcabc
        }
        Warning::ThisIsATop10Password => StrengthFeedback::Top10Password,
        Warning::ThisIsATop100Password => StrengthFeedback::Top100Password,
        Warning::ThisIsACommonPassword => StrengthFeedback::CommonPassword,
        Warning::ThisIsSimilarToACommonlyUsedPassword => StrengthFeedback::SimilarToCommonPassword,
        Warning::SequencesLikeAbcAreEasyToGuess => StrengthFeedback::SequencesLikeAbc,
        Warning::RecentYearsAreEasyToGuess => StrengthFeedback::RecentYears,
        Warning::AWordByItselfIsEasyToGuess => StrengthFeedback::WordByItself,
        Warning::DatesAreOftenEasyToGuess => StrengthFeedback::Dates,
        Warning::NamesAndSurnamesByThemselvesAreEasyToGuess => StrengthFeedback::NamesByThemselves,
        Warning::CommonNamesAndSurnamesAreEasyToGuess => StrengthFeedback::CommonNames,
    }
}

fn suggestion_code(suggestion: Suggestion) -> StrengthFeedback {
    match suggestion {
        Suggestion::UseAFewWordsAvoidCommonPhrases => StrengthFeedback::UseAFewWords,
        Suggestion::NoNeedForSymbolsDigitsOrUppercaseLetters => StrengthFeedback::NoNeedForSymbols,
        Suggestion::AddAnotherWordOrTwo => StrengthFeedback::AddAnotherWord,
        Suggestion::CapitalizationDoesntHelpVeryMuch => StrengthFeedback::CapitalsDontHelp,
        Suggestion::AllUppercaseIsAlmostAsEasyToGuessAsAllLowercase => {
            StrengthFeedback::AllCapitalsDontHelp
        }
        Suggestion::ReversedWordsArentMuchHarderToGuess => StrengthFeedback::ReversedWordsDontHelp,
        Suggestion::PredictableSubstitutionsDontHelpVeryMuch => {
            StrengthFeedback::PredictableSubstitutions
        }
        Suggestion::UseALongerKeyboardPatternWithMoreTurns => {
            StrengthFeedback::LongerKeyboardPattern
        }
        Suggestion::AvoidRepeatedWordsAndCharacters => StrengthFeedback::AvoidRepeats,
        Suggestion::AvoidSequences => StrengthFeedback::AvoidSequences,
        Suggestion::AvoidRecentYears => StrengthFeedback::AvoidRecentYears,
        Suggestion::AvoidYearsThatAreAssociatedWithYou => StrengthFeedback::AvoidYearsAboutYou,
        Suggestion::AvoidDatesAndYearsThatAreAssociatedWithYou => {
            StrengthFeedback::AvoidDatesAboutYou
        }
    }
}

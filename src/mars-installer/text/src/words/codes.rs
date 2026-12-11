use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::Contents;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::Need;
use mars_install_proto::Partition;
use mars_install_proto::Refusal;
use mars_install_proto::RepairJob;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Step;
use mars_install_proto::StrengthFeedback;
use mars_install_proto::UndoPointKind;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::screens::disk;
use crate::format;

pub(crate) const DISCONNECTED: &str =
    "The installer stopped answering. Waiting for it to come back…";
pub(crate) const NOT_CONTROLLER: &str = "Another window is installing Mars.";
const CANT_READ: &str = "That disk can't be read.";

#[must_use]
pub(crate) fn refusal(why: &Refusal) -> String {
    match why {
        Refusal::NotUefi => "The USB stick started in legacy mode. Restart, and pick its UEFI entry in the boot menu.".to_owned(),
        Refusal::ReadOnly => "This disk is read-only.".to_owned(),
        Refusal::TooSmall { need_bytes, have_bytes } => format!(
            "Mars needs {}. This disk has {}.",
            format::bytes(*need_bytes),
            format::bytes(*have_bytes)
        ),
        Refusal::Mounted { device, at } => format!("{device} is in use at {at}."),
        Refusal::SwapOn { device } => format!("{device} is in use as swap."),
        Refusal::Held { device, holder } => format!("{device} is in use by {holder}."),
        Refusal::Busy { device } => format!("{device} is busy."),
        Refusal::FirmwareRaid { .. } => "This disk is part of a RAID set made by the computer's firmware.".to_owned(),
        Refusal::SharedId => "Two disks here share one ID, so Mars can't tell them apart.".to_owned(),
        Refusal::CantTell { .. } => "Mars can't read this disk well enough to be sure what's on it.".to_owned(),
        Refusal::UnalignedStart { .. } => {
            "This partition doesn't start where Mars can safely shrink it.".to_owned()
        }
        Refusal::Hibernated { .. } => "Windows is hibernated, not shut down. Start Windows and shut it down while holding Shift.".to_owned(),
        Refusal::Bitlocker { .. } => "Windows' drive is locked with BitLocker, so it can't be shrunk. Turn BitLocker off in Windows first.".to_owned(),
        Refusal::NtfsDirty { .. } => "Windows didn't shut down cleanly. Start Windows and shut it down.".to_owned(),
        Refusal::MbrTable => "This disk uses the old MBR layout. Mars can go beside another system only on a GPT disk.".to_owned(),
        Refusal::NoRoom { need_bytes, have_bytes } => format!(
            "There's room for {}. Mars needs {}.",
            format::bytes(*have_bytes),
            format::bytes(*need_bytes)
        ),
        Refusal::CantShrinkFs { fs } => format!("A {fs} file system can't be shrunk."),
        Refusal::CantShrinkEncrypted => "An encrypted partition can't be shrunk.".to_owned(),
        Refusal::CantShrinkLvm => "An LVM volume can't be shrunk.".to_owned(),
        Refusal::BtrfsMultiDevice => "This Btrfs file system spans more than one disk.".to_owned(),
        Refusal::BtrfsDuplicateFsid => "Two Btrfs file systems here share one ID.".to_owned(),
        Refusal::LinuxHibernated { .. } => "The other Linux is hibernated. Start it and shut it down.".to_owned(),
        Refusal::LinuxUnclean { .. } => "The other Linux didn't shut down cleanly. Start it and shut it down.".to_owned(),
        Refusal::ForeignXbootldr { .. } => "Another system's start-up partition is in the way.".to_owned(),
        Refusal::NameCollision => "Another system here already uses the name Mars.".to_owned(),
        Refusal::ShrinkNotChecked => "Check it first.".to_owned(),
        Refusal::HybridMbr => "This disk's partition table mixes the old and new layouts, so Mars can't change it safely.".to_owned(),
        Refusal::DamagedGpt => "This disk's partition table is damaged. Repair it from the other system first.".to_owned(),
        Refusal::NoTable => "This disk has no partition table. Erase it to put Mars on it.".to_owned(),
        Refusal::DynamicDisk => "Windows made this a dynamic disk, which Mars can't change.".to_owned(),
        Refusal::NvramNotWritable => "The computer's firmware won't take a new start-up entry, so Mars can't go beside another system here.".to_owned(),
        Refusal::OnBattery => "Connect the charger. Making room needs mains power.".to_owned(),
        Refusal::ShrinkCheckFailed { device } => format!("{device} has errors. Repair it from its own system first."),
        Refusal::ShrinkCheckStale => "This partition changed since it was checked. Check it again.".to_owned(),
    }
}

#[must_use]
pub(crate) fn reply_words(refused: &RequestRefusal) -> String {
    match refused {
        RequestRefusal::DiskRefused { why } => refusal(why),
        RequestRefusal::AnswerRejected { problems } => problem_words(problems),
        RequestRefusal::StepFailed { error } => error_words(*error).to_owned(),
        RequestRefusal::AnswersMissing { needs } if !needs.is_empty() => {
            let names: Vec<&str> = needs.iter().copied().map(need_name).collect();
            format!("Still missing: {}.", names.join(", "))
        }
        RequestRefusal::AnswersMissing { .. } => "Some answers are still missing.".to_owned(),
        RequestRefusal::BadMessage | RequestRefusal::UnknownRole { .. } => {
            "The installer didn't understand that.".to_owned()
        }
        RequestRefusal::HelloFirst => "The installer isn't ready yet.".to_owned(),
        RequestRefusal::ProtoMismatch { .. } => {
            "This window and the installer don't match. Write the USB stick again.".to_owned()
        }
        RequestRefusal::NotController => NOT_CONTROLLER.to_owned(),
        RequestRefusal::WrongState | RequestRefusal::BitlockerAckNotAsked => {
            "That can't be done now.".to_owned()
        }
        RequestRefusal::Busy => "The installer is busy. Try again in a moment.".to_owned(),
        RequestRefusal::DiskGone => "That disk is gone.".to_owned(),
        RequestRefusal::DiskChanged => "The disk changed. Pick it again.".to_owned(),
        RequestRefusal::CantRead => CANT_READ.to_owned(),
        RequestRefusal::StalePlan | RequestRefusal::DigestMismatch => {
            "The disk changed. Go back and pick it again.".to_owned()
        }
        RequestRefusal::TypedWordWrong => "That isn't the word.".to_owned(),
        RequestRefusal::BitlockerAckMissing => {
            "Tick that you have the BitLocker recovery key first.".to_owned()
        }
        RequestRefusal::NotOffered => "That isn't offered here.".to_owned(),
        RequestRefusal::WrongSecret => {
            "That passphrase or recovery key doesn't open this disk.".to_owned()
        }
        RequestRefusal::MarsHibernated => {
            "Mars is hibernated on this disk. Start Mars and shut it down first.".to_owned()
        }
        RequestRefusal::MediumUnchecked => {
            "The USB stick is still being checked. Try again in a moment.".to_owned()
        }
        RequestRefusal::MediumFailed => {
            "This USB stick is damaged. Write it again, or use another stick.".to_owned()
        }
    }
}

#[must_use]
pub(crate) fn problem_words(problems: &[AnswerProblem]) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for problem in problems {
        let line = problem_line(*problem);
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines.join(" ")
}

#[must_use]
fn problem_line(problem: AnswerProblem) -> &'static str {
    match problem {
        AnswerProblem::Empty => "Fill this in.",
        AnswerProblem::TooLong => "That's too long.",
        AnswerProblem::BadFirstCharacter => "Start with a small letter.",
        AnswerProblem::BadCharacter => "Small letters, digits, - and _ only.",
        AnswerProblem::ControlCharacter => "That has a character that can't be used.",
        AnswerProblem::Reserved => "That name is taken by the system. Pick another.",
        AnswerProblem::HyphenAtEdge => "Don't start or end with -.",
        AnswerProblem::EmptyLabel => "That name has an empty part.",
        AnswerProblem::LabelTooLong => "A part of that name is too long.",
        AnswerProblem::UnknownLayout | AnswerProblem::UnknownKeymap => {
            "That layout isn't on this USB stick."
        }
        AnswerProblem::UnknownLocale => "That language isn't on this USB stick.",
        AnswerProblem::UnknownZone => "That place isn't known.",
        AnswerProblem::UnknownTheme => "That look isn't on this USB stick.",
        AnswerProblem::Mismatch => "They don't match.",
        AnswerProblem::Weak => "That passphrase is weak.",
        AnswerProblem::Untypable => "Some characters can't be typed at the start screen.",
        AnswerProblem::KeyboardFirst => "Pick a keyboard first.",
        AnswerProblem::UnknownVersion
        | AnswerProblem::NoDevice
        | AnswerProblem::NoKeys
        | AnswerProblem::TooManyKeys
        | AnswerProblem::KeyCodeOutOfRange
        | AnswerProblem::ModifierLast
        | AnswerProblem::KeyBeforeLast => "That key couldn't be saved.",
        AnswerProblem::UserFirst => "Set up the account first.",
        AnswerProblem::NotConnected => "This computer isn't connected to Wi-Fi.",
    }
}

#[must_use]
fn need_name(need: Need) -> &'static str {
    match need {
        Need::Answer { kind } => answer_name(kind),
        Need::RecoveryKeySaved => "saving the recovery key",
        Need::Finish => "Install",
    }
}

#[must_use]
fn answer_name(kind: AnswerKind) -> &'static str {
    match kind {
        AnswerKind::Keyboard => "keyboard",
        AnswerKind::Language => "language",
        AnswerKind::Timezone => "time zone",
        AnswerKind::Hostname => "computer name",
        AnswerKind::User => "account",
        AnswerKind::DiskPassphrase => "disk passphrase",
        AnswerKind::Theme => "look",
        AnswerKind::Wifi => "Wi-Fi",
        AnswerKind::SecureBootAfterFirstStart => "Secure Boot",
        AnswerKind::CopilotKey => "Copilot key",
    }
}

#[must_use]
pub(crate) fn error_words(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::DiskChanged => "The disk changed while Mars was being installed.",
        ErrorCode::ToolFailed => "A step stopped with an error.",
        ErrorCode::VerifyFailed => "What was copied doesn't match the USB stick.",
        ErrorCode::NotEnoughSpace => "The disk ran out of room.",
        ErrorCode::ImageDamaged => "Part of the USB stick can't be read. Write the stick again.",
        ErrorCode::FirmwareRefused => "The computer's firmware refused the new start-up entry.",
        ErrorCode::FirmwareRestoreFailed => {
            "The start-up order couldn't be put back. The computer may start another system first."
        }
        ErrorCode::PowerLost => "The power was cut.",
        ErrorCode::Cancelled => "The install was stopped.",
        ErrorCode::AnswerRefused => "One of your answers couldn't be used. Go back and check it.",
    }
}

#[must_use]
pub(crate) fn step_line(step: Step) -> String {
    let when = match step {
        Step::Preflight => "while checking the disk",
        Step::Shrink => "while making room",
        Step::Partition => "while setting up the disk",
        Step::Format => "while preparing the disk",
        Step::WriteImage => "while copying Mars",
        Step::Keys => "while setting up the disk lock",
        Step::ApplyAnswers => "while applying your answers",
        Step::MachinePackages => "while adding this computer's drivers",
        Step::BootSetup => "while setting up start-up",
        Step::Checks => "while checking the install",
        Step::FirmwareEntry => "while adding the start-up entry",
        Step::Finalize => "while finishing up",
    };
    format!("It stopped {when}.")
}

#[must_use]
pub(crate) fn effect_line(effect: &DiskEffect) -> &'static str {
    match effect {
        DiskEffect::Untouched => "Nothing on the disk was changed.",
        DiskEffect::RolledBack => "The disk is back as it was.",
        DiskEffect::ChangedSafely { .. } => {
            "A few parts of the disk were changed, and nothing on it was lost."
        }
        DiskEffect::Unfinished { .. } => {
            "The disk is part-way set up. Start from this USB stick again to finish or undo it."
        }
    }
}

#[must_use]
pub(crate) fn change(change: &DiskChange) -> String {
    match change {
        DiskChange::PartitionTableWritten { disk } => {
            format!("The partition table on {disk} was written.")
        }
        DiskChange::PartitionCreated { .. } => "A partition for Mars was made.".to_owned(),
        DiskChange::PartitionShrunk {
            from_bytes,
            to_bytes,
            ..
        } => format!(
            "A partition shrank from {} to {}.",
            format::bytes(*from_bytes),
            format::bytes(*to_bytes)
        ),
        DiskChange::FilesystemShrunk {
            from_bytes,
            to_bytes,
            ..
        } => format!(
            "A partition's file system shrank from {} to {}, but the partition itself didn't.",
            format::bytes(*from_bytes),
            format::bytes(*to_bytes)
        ),
        DiskChange::FileAddedToEsp { path } => format!("A start-up file was added: {path}"),
        DiskChange::FirmwareEntryAdded { .. } => "A start-up entry was added.".to_owned(),
        DiskChange::StartupFilesWritten => "Mars's start-up files were written again.".to_owned(),
        DiskChange::SystemSetAside { .. } => "The old system was kept aside, as it was.".to_owned(),
        DiskChange::NeighbourUnverified { .. } => {
            "The shrunk partition couldn't be read back. Check it before you use it.".to_owned()
        }
        DiskChange::FilesystemRepaired { .. } => {
            "The partition's file system needed a repair, so nothing was shrunk.".to_owned()
        }
        DiskChange::StartupOrderMayHaveChanged => {
            "The computer's start-up order may have changed.".to_owned()
        }
    }
}

#[must_use]
pub(crate) fn stage_line(stage: UnfinishedStage) -> &'static str {
    match stage {
        UnfinishedStage::NothingChanged => "It stopped before anything on the disk changed.",
        UnfinishedStage::ShrinkInterrupted => {
            "It stopped while making room. The other system may need a check before it starts."
        }
        UnfinishedStage::ShrunkOnly => "Room was made for Mars, and nothing else was changed.",
        UnfinishedStage::Partial => "It stopped part-way. What was set up can't start yet.",
        UnfinishedStage::Complete => "Mars is on the disk, but the last steps didn't run.",
        UnfinishedStage::UnreadableRecord => {
            "It left a record Mars can't read, so what was done can't be told."
        }
    }
}

#[must_use]
fn leaving_forgets(stage: UnfinishedStage) -> bool {
    matches!(
        stage,
        UnfinishedStage::ShrinkInterrupted | UnfinishedStage::ShrunkOnly
    )
}

#[must_use]
pub(crate) fn action_name(stage: UnfinishedStage, action: UnfinishedAction) -> &'static str {
    match action {
        UnfinishedAction::InstallAgain => "Install again",
        UnfinishedAction::Remove => "Remove what was set up",
        UnfinishedAction::Finish => "Finish the install",
        UnfinishedAction::Leave if leaving_forgets(stage) => "Leave it as it is",
        UnfinishedAction::Leave => "Leave it for now",
        UnfinishedAction::Forget => "Forget the record",
    }
}

#[must_use]
pub(crate) fn action_line(stage: UnfinishedStage, action: UnfinishedAction) -> &'static str {
    match action {
        UnfinishedAction::InstallAgain => {
            "Start over with the same disk. Room already made is used, not made again."
        }
        UnfinishedAction::Remove => {
            "Mars's parts are removed and the start-up menu goes back to how it was."
        }
        UnfinishedAction::Finish => "Runs the last checks and makes Mars start.",
        UnfinishedAction::Leave if leaving_forgets(stage) => {
            "Nothing on the disk changes, and you're not asked about it again."
        }
        UnfinishedAction::Leave => {
            "Nothing changes. You're asked again the next time this USB stick starts."
        }
        UnfinishedAction::Forget => "Nothing on any disk changes. Mars stops asking about it.",
    }
}

#[must_use]
pub(crate) fn action_next(action: UnfinishedAction) -> &'static str {
    match action {
        UnfinishedAction::InstallAgain => "Install again",
        UnfinishedAction::Remove => "Remove",
        UnfinishedAction::Finish => "Finish",
        UnfinishedAction::Leave => "Continue",
        UnfinishedAction::Forget => "Forget",
    }
}

#[must_use]
pub(crate) fn feedback_line(feedback: StrengthFeedback) -> &'static str {
    match feedback {
        StrengthFeedback::SameAsLogin => "It's the same as your password.",
        StrengthFeedback::StraightRowsOfKeys => "Straight rows of keys are easy to guess.",
        StrengthFeedback::ShortKeyboardPatterns => "Short keyboard patterns are easy to guess.",
        StrengthFeedback::RepeatsLikeAaa => "Repeats like “aaa” are easy to guess.",
        StrengthFeedback::RepeatsLikeAbcabc => "Repeats like “abcabc” are easy to guess.",
        StrengthFeedback::Top10Password => "This is one of the most used passwords.",
        StrengthFeedback::Top100Password => "This is a very common password.",
        StrengthFeedback::CommonPassword => "This is a common password.",
        StrengthFeedback::SimilarToCommonPassword => "This is close to a common password.",
        StrengthFeedback::SequencesLikeAbc => "Sequences like “abc” or “6543” are easy to guess.",
        StrengthFeedback::RecentYears => "Recent years are easy to guess.",
        StrengthFeedback::WordByItself => "A word by itself is easy to guess.",
        StrengthFeedback::Dates => "Dates are easy to guess.",
        StrengthFeedback::NamesByThemselves => "Names by themselves are easy to guess.",
        StrengthFeedback::CommonNames => "Common names are easy to guess.",
        StrengthFeedback::UseAFewWords => "Use a few words, and avoid common phrases.",
        StrengthFeedback::NoNeedForSymbols => "No need for symbols, digits or capitals.",
        StrengthFeedback::AddAnotherWord => "Add another word or two. Uncommon words are better.",
        StrengthFeedback::CapitalsDontHelp => "Capitals don't help much.",
        StrengthFeedback::AllCapitalsDontHelp => {
            "All capitals are almost as easy to guess as none."
        }
        StrengthFeedback::ReversedWordsDontHelp => {
            "Words spelled backwards aren't much harder to guess."
        }
        StrengthFeedback::PredictableSubstitutions => "Swaps like “@” for “a” don't help much.",
        StrengthFeedback::LongerKeyboardPattern => "Use a longer keyboard pattern with more turns.",
        StrengthFeedback::AvoidRepeats => "Avoid repeated words and characters.",
        StrengthFeedback::AvoidSequences => "Avoid sequences.",
        StrengthFeedback::AvoidRecentYears => "Avoid recent years.",
        StrengthFeedback::AvoidYearsAboutYou => "Avoid years that are about you.",
        StrengthFeedback::AvoidDatesAboutYou => "Avoid dates and years that are about you.",
    }
}

#[must_use]
pub(crate) fn contents_name(partition: &Partition) -> String {
    if let Some(system) = &partition.system {
        return system.name.clone();
    }
    match &partition.contents {
        Contents::Filesystem {
            label: Some(label), ..
        } if !label.is_empty() => label.clone(),
        Contents::Filesystem { fs, .. } => format!("{fs} {}", disk::UNNAMED.to_lowercase()),
        Contents::Swap { .. } => "Swap".to_owned(),
        Contents::Luks => "Encrypted partition".to_owned(),
        Contents::BitLocker => "BitLocker drive".to_owned(),
        Contents::RaidMember | Contents::FirmwareRaidMember => "RAID member".to_owned(),
        Contents::LvmMember => "LVM volume".to_owned(),
        Contents::Unknown => "Unknown data".to_owned(),
    }
}

#[must_use]
pub(crate) fn undo_point_title(kind: UndoPointKind, when: &str) -> String {
    match kind {
        UndoPointKind::Update => format!("Before the update of {when}"),
        UndoPointKind::Install => format!("Before apps were added, {when}"),
        UndoPointKind::Remove => format!("Before apps were removed, {when}"),
        UndoPointKind::Undid => format!("Before you undid it, {when}"),
    }
}

#[must_use]
pub(crate) fn kernel_line(kernel: &str) -> String {
    format!("Kernel {kernel}")
}

#[must_use]
pub(crate) fn job_running(job: RepairJob) -> &'static str {
    match job {
        RepairJob::FixStartup => "Fixing start-up…",
        RepairJob::UndoToSnapshot => "Setting up the undo…",
        RepairJob::ReinstallKeepFiles => "Reinstalling Mars…",
    }
}

#[must_use]
pub(crate) fn job_done(job: RepairJob) -> &'static str {
    match job {
        RepairJob::FixStartup => "Start-up is fixed",
        RepairJob::UndoToSnapshot => "The undo is set up",
        RepairJob::ReinstallKeepFiles => "Mars is reinstalled",
    }
}

#[must_use]
pub(crate) fn job_done_line(job: RepairJob) -> &'static str {
    match job {
        RepairJob::FixStartup => "Restart, then take out the USB stick when the screen goes dark.",
        RepairJob::UndoToSnapshot => {
            "It happens the next time this computer starts. Restart, then take out the USB stick when the screen goes dark."
        }
        RepairJob::ReinstallKeepFiles => {
            "Your files and accounts are where they were. Restart, then take out the USB stick when the screen goes dark."
        }
    }
}

#[must_use]
pub(crate) fn job_failed(job: RepairJob) -> &'static str {
    match job {
        RepairJob::FixStartup => "Couldn't fix start-up",
        RepairJob::UndoToSnapshot => "Couldn't set up the undo",
        RepairJob::ReinstallKeepFiles => "Couldn't reinstall Mars",
    }
}

use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use crate::journal::Phase;
use crate::journal::RootName;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    Nothing,
    CleanUp,
    Offer {
        stage: UnfinishedStage,
        offers: Vec<UnfinishedAction>,
    },
}

pub(super) fn judged(
    root: Option<RootName>,
    journal: Option<Phase>,
    nvram: Option<Phase>,
    removable: bool,
) -> Verdict {
    match (journal, root, nvram) {
        (Some(Phase::Done), _, _) | (None, Some(RootName::Finished), Some(_)) => Verdict::CleanUp,
        (Some(Phase::Checked | Phase::EntryWriting | Phase::EntryWritten), _, _) => offer(
            UnfinishedStage::Complete,
            &[UnfinishedAction::Finish, UnfinishedAction::Leave],
        ),
        (None, root, Some(phase))
            if root != Some(RootName::Installing) && !reached_partitions(phase) =>
        {
            by_variable(phase)
        }
        _ if removable => offer(
            UnfinishedStage::Partial,
            &[
                UnfinishedAction::InstallAgain,
                UnfinishedAction::Remove,
                UnfinishedAction::Leave,
            ],
        ),
        (Some(_), _, _) | (None, Some(RootName::Installing), _) => partial(),
        (None, _, Some(phase)) => by_variable(phase),
        (None, _, None) => Verdict::Nothing,
    }
}

fn reached_partitions(phase: Phase) -> bool {
    phase >= Phase::PartitionsPlanned && phase != Phase::Done
}

fn by_variable(phase: Phase) -> Verdict {
    match phase {
        Phase::Preflight | Phase::Done => Verdict::CleanUp,
        Phase::ShrinkPlanned | Phase::ShrinkRunning | Phase::ShrinkFsDone => offer(
            UnfinishedStage::ShrinkInterrupted,
            &[UnfinishedAction::Leave],
        ),
        Phase::ShrinkDone | Phase::PartitionsPlanned => offer(
            UnfinishedStage::ShrunkOnly,
            &[UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
        ),
        Phase::Formatting
        | Phase::Formatted
        | Phase::Writing
        | Phase::Applying
        | Phase::Boot
        | Phase::Checked
        | Phase::EntryWriting
        | Phase::EntryWritten => partial(),
    }
}

fn partial() -> Verdict {
    offer(
        UnfinishedStage::Partial,
        &[UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    )
}

fn offer(stage: UnfinishedStage, offers: &[UnfinishedAction]) -> Verdict {
    Verdict::Offer {
        stage,
        offers: offers.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_complete_install_offers_finish_and_a_done_one_is_cleaned_up() {
        for phase in [Phase::Checked, Phase::EntryWriting, Phase::EntryWritten] {
            assert_eq!(
                judged(Some(RootName::Installing), Some(phase), None, false),
                offer(
                    UnfinishedStage::Complete,
                    &[UnfinishedAction::Finish, UnfinishedAction::Leave]
                )
            );
        }
        assert_eq!(
            judged(Some(RootName::Finished), Some(Phase::Checked), None, false),
            offer(
                UnfinishedStage::Complete,
                &[UnfinishedAction::Finish, UnfinishedAction::Leave]
            )
        );
        assert_eq!(
            judged(Some(RootName::Finished), Some(Phase::Done), None, false),
            Verdict::CleanUp
        );
    }

    #[test]
    fn our_partitions_before_the_checks_are_a_partial_install() {
        assert_eq!(
            judged(
                Some(RootName::Installing),
                Some(Phase::Writing),
                None,
                false
            ),
            partial()
        );
        assert_eq!(
            judged(Some(RootName::Installing), None, None, false),
            partial()
        );
    }

    #[test]
    fn a_beside_install_cut_before_its_journal_can_be_removed_from_its_record() {
        assert_eq!(
            judged(None, None, Some(Phase::PartitionsPlanned), true),
            offer(
                UnfinishedStage::Partial,
                &[
                    UnfinishedAction::InstallAgain,
                    UnfinishedAction::Remove,
                    UnfinishedAction::Leave,
                ],
            )
        );
    }

    #[test]
    fn the_variable_decides_before_removal_until_the_partitions_were_planned() {
        let removable = offer(
            UnfinishedStage::Partial,
            &[
                UnfinishedAction::InstallAgain,
                UnfinishedAction::Remove,
                UnfinishedAction::Leave,
            ],
        );
        let interrupted = offer(
            UnfinishedStage::ShrinkInterrupted,
            &[UnfinishedAction::Leave],
        );
        let shrunk_only = offer(
            UnfinishedStage::ShrunkOnly,
            &[UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
        );
        let cases = [
            (Phase::Preflight, Verdict::CleanUp),
            (Phase::ShrinkPlanned, interrupted.clone()),
            (Phase::ShrinkRunning, interrupted.clone()),
            (Phase::ShrinkFsDone, interrupted),
            (Phase::ShrinkDone, shrunk_only),
            (Phase::PartitionsPlanned, removable.clone()),
            (Phase::Formatting, removable.clone()),
            (Phase::Formatted, removable.clone()),
            (Phase::Writing, removable.clone()),
            (Phase::Applying, removable.clone()),
            (Phase::Boot, removable.clone()),
            (Phase::Checked, removable.clone()),
            (Phase::EntryWriting, removable.clone()),
            (Phase::EntryWritten, removable),
            (Phase::Done, Verdict::CleanUp),
        ];
        for (phase, verdict) in cases {
            assert_eq!(judged(None, None, Some(phase), true), verdict, "{phase:?}");
        }
    }

    #[test]
    fn a_partial_beside_install_can_be_removed() {
        assert_eq!(
            judged(Some(RootName::Installing), Some(Phase::Writing), None, true),
            offer(
                UnfinishedStage::Partial,
                &[
                    UnfinishedAction::InstallAgain,
                    UnfinishedAction::Remove,
                    UnfinishedAction::Leave
                ]
            )
        );
    }

    #[test]
    fn a_finished_disk_with_nothing_left_is_nothing() {
        assert_eq!(
            judged(Some(RootName::Finished), None, None, false),
            Verdict::Nothing
        );
        assert_eq!(judged(None, None, None, false), Verdict::Nothing);
    }

    #[test]
    fn the_variable_alone_tells_how_far_a_shrink_got() {
        assert_eq!(
            judged(None, None, Some(Phase::Preflight), false),
            Verdict::CleanUp
        );
        assert_eq!(
            judged(None, None, Some(Phase::ShrinkRunning), false),
            offer(
                UnfinishedStage::ShrinkInterrupted,
                &[UnfinishedAction::Leave]
            )
        );
        assert_eq!(
            judged(None, None, Some(Phase::PartitionsPlanned), false),
            offer(
                UnfinishedStage::ShrunkOnly,
                &[UnfinishedAction::InstallAgain, UnfinishedAction::Leave]
            )
        );
        assert_eq!(
            judged(
                Some(RootName::Finished),
                None,
                Some(Phase::EntryWritten),
                false
            ),
            Verdict::CleanUp
        );
    }
}

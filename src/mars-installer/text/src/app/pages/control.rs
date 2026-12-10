use mars_install_proto::StepStatus;

use crate::app::flow::Flow;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::words;
use crate::words::control;
use crate::words::keys;
use crate::words::progress;

const STEP_WIDTH: usize = 34;

impl Flow {
    #[must_use]
    pub(in crate::app) fn control_page(&self) -> Page {
        let mut rows = vec![
            Row::text(words::NOT_CONTROLLER, Tone::Quiet),
            Row::blank(),
            Row::text(control::PROGRESS, Tone::Strong),
        ];
        if let Some(state) = &self.engine.state {
            for (step, status) in &state.steps {
                let (said, tone) = match status {
                    StepStatus::Pending => (progress::PENDING.to_owned(), Tone::Quiet),
                    StepStatus::Running {
                        progress: Some(done),
                    } => (progress::percent(done.done, done.total), Tone::Strong),
                    StepStatus::Running { progress: None } => {
                        (progress::RUNNING.to_owned(), Tone::Strong)
                    }
                    StepStatus::Done => (progress::DONE.to_owned(), Tone::Plain),
                    StepStatus::Failed => (progress::FAILED.to_owned(), Tone::Danger),
                    StepStatus::Skipped => (progress::SKIPPED.to_owned(), Tone::Quiet),
                };
                rows.push(Row::of(vec![Para::of(vec![
                    Piece::new(
                        &format!("{:STEP_WIDTH$}", progress::step_name(*step)),
                        Tone::Plain,
                    ),
                    Piece::new(&said, tone),
                ])]));
            }
        }
        Page {
            title: control::TITLE.to_owned(),
            line: control::LINE.to_owned(),
            rows,
            next: Some(Hint::new(keys::ENTER, control::TAKE_OVER)),
            ..Page::default()
        }
    }
}

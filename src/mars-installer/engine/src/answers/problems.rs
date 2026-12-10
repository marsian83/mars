use mars_install_proto::AnswerProblem;

#[derive(Default)]
pub(super) struct Problems(Vec<AnswerProblem>);

impl Problems {
    pub(super) fn add(&mut self, problem: AnswerProblem) {
        if !self.0.contains(&problem) {
            self.0.push(problem);
        }
    }

    pub(super) fn into_result(self) -> Result<(), Vec<AnswerProblem>> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(self.0)
        }
    }
}

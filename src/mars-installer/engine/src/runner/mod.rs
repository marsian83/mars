mod child_fds;
mod dry_run;
#[cfg(feature = "test-support")]
mod fake;
mod locked_bytes;
mod real;
mod tool_call;

pub use dry_run::DryRunner;
#[cfg(feature = "test-support")]
pub use fake::FakeRunner;
#[cfg(feature = "test-support")]
pub use fake::RecordedCall;
pub use locked_bytes::LOCKED_CAPACITY;
pub use locked_bytes::LockedBytes;
pub use real::RealRunner;
pub use tool_call::ChildFd;
pub use tool_call::Effect;
pub use tool_call::Interruption;
pub use tool_call::RunError;
pub use tool_call::SecretInput;
pub use tool_call::SecretKind;
pub use tool_call::ToolCall;
pub use tool_call::ToolOutput;

pub trait Runner {
    fn run(&self, call: &ToolCall<'_>)
    -> impl Future<Output = Result<ToolOutput, RunError>> + Send;
}

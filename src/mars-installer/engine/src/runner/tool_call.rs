use std::fmt;
use std::fmt::Write;
use std::time::Duration;

use super::LockedBytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Reads,
    Writes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interruption {
    OnTimeoutOrDrop,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    TemporaryKey,
    Passphrase,
    PreviousPassphrase,
    RecoveryKey,
    AccountPassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildFd {
    Three,
    Four,
}

#[derive(Clone)]
pub struct SecretInput<'secret> {
    pub fd: ChildFd,
    pub kind: SecretKind,
    pub value: &'secret LockedBytes,
}

#[derive(Debug, Clone)]
pub struct ToolCall<'secret> {
    pub program: &'static str,
    pub args: Vec<String>,
    pub timeout: Duration,
    pub effect: Effect,
    pub interruption: Interruption,
    pub input: Option<String>,
    pub secrets: Vec<SecretInput<'secret>>,
    pub secret_stdout: Option<SecretKind>,
}

impl ChildFd {
    #[must_use]
    pub fn number(self) -> i32 {
        match self {
            Self::Three => 3,
            Self::Four => 4,
        }
    }

    #[must_use]
    pub fn path(self) -> String {
        format!("/dev/fd/{}", self.number())
    }
}

impl fmt::Display for SecretKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TemporaryKey => "temporary_key",
            Self::Passphrase => "passphrase",
            Self::PreviousPassphrase => "previous_passphrase",
            Self::RecoveryKey => "recovery_key",
            Self::AccountPassword => "account_password",
        })
    }
}

impl fmt::Debug for SecretInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}<{}", self.fd.number(), self.kind)
    }
}

impl<'secret> ToolCall<'secret> {
    #[must_use]
    pub fn new(program: &'static str, args: &[&str], timeout: Duration) -> Self {
        Self {
            program,
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            timeout,
            effect: Effect::Reads,
            interruption: Interruption::OnTimeoutOrDrop,
            input: None,
            secrets: Vec::new(),
            secret_stdout: None,
        }
    }

    #[must_use]
    pub fn write(program: &'static str, args: &[&str], timeout: Duration) -> Self {
        Self {
            effect: Effect::Writes,
            ..Self::new(program, args, timeout)
        }
    }

    #[must_use]
    pub fn rewrite_in_place(program: &'static str, args: &[&str]) -> Self {
        Self {
            interruption: Interruption::Never,
            ..Self::write(program, args, Duration::MAX)
        }
    }

    #[must_use]
    pub fn with_input(self, input: String) -> Self {
        Self {
            input: Some(input),
            ..self
        }
    }

    #[must_use]
    pub fn with_secret(
        mut self,
        fd: ChildFd,
        kind: SecretKind,
        value: &'secret LockedBytes,
    ) -> Self {
        assert!(
            self.secrets.iter().all(|secret| secret.fd != fd),
            "each secret has a descriptor of its own"
        );
        self.secrets.push(SecretInput { fd, kind, value });
        self
    }

    #[must_use]
    pub fn with_secret_stdout(self, kind: SecretKind) -> Self {
        Self {
            secret_stdout: Some(kind),
            ..self
        }
    }

    #[must_use]
    pub fn script_key(&self) -> String {
        let mut key = self.to_string();
        for secret in &self.secrets {
            write!(key, " {secret:?}").expect("writing to a String never fails");
        }
        key
    }
}

impl fmt::Display for ToolCall<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.program)?;
        for arg in &self.args {
            write!(f, " {arg}")?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct ToolOutput {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub secret_stdout: Option<LockedBytes>,
}

impl ToolOutput {
    #[must_use]
    pub fn succeeded(&self) -> bool {
        self.exit_code == 0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("{call}: could not start: {source}")]
    Spawn {
        call: String,
        source: std::io::Error,
    },
    #[error("{call}: still running after {timeout:?}")]
    TimedOut { call: String, timeout: Duration },
    #[error("{call}: ended by a signal")]
    Signalled { call: String },
    #[error("{call}: no scripted reply")]
    NotScripted { call: String },
    #[error("{call}: a dry run writes nothing")]
    DryRun { call: String },
}

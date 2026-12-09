#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Starting,
    Pairing,
    Password,
    SignIn,
    Connecting,
    Connected,
    LoggedOut,
}

impl State {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            State::Starting => "starting",
            State::Pairing => "pairing",
            State::Password => "password",
            State::SignIn => "sign-in",
            State::Connecting => "connecting",
            State::Connected => "connected",
            State::LoggedOut => "logged-out",
        }
    }
}

pub(super) struct Said {
    pub(super) state: State,
    pub(super) pairing_code: String,
    pub(super) account: String,
    pub(super) title: String,
    pub(super) picture: String,
}

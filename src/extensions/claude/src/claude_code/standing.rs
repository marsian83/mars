#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    Off,
    RunByHand,
    SignedOut,
    NotAllowed,
    Untrusted,
    Offline,
    Starting,
    TryingAgain,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Server {
    Missing,
    Running,
    BetweenTries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact, read from its own place"
)]
pub(super) struct Facts {
    pub(super) on: bool,
    pub(super) run_by_hand: bool,
    pub(super) signed_in: bool,
    pub(super) allowed: bool,
    pub(super) trusted: bool,
    pub(super) online: bool,
    pub(super) server: Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Start,
    Stop,
}

impl Facts {
    #[must_use]
    pub(super) fn standing(self) -> Standing {
        if self.run_by_hand {
            Standing::RunByHand
        } else if !self.on {
            Standing::Off
        } else if !self.signed_in {
            Standing::SignedOut
        } else if !self.allowed {
            Standing::NotAllowed
        } else if !self.trusted {
            Standing::Untrusted
        } else if !self.online {
            Standing::Offline
        } else {
            match self.server {
                Server::Missing => Standing::Starting,
                Server::Running => Standing::Ready,
                Server::BetweenTries => Standing::TryingAgain,
            }
        }
    }

    #[must_use]
    pub(super) fn step(self) -> Option<Step> {
        let may_serve = matches!(
            self.standing(),
            Standing::Offline | Standing::Starting | Standing::TryingAgain | Standing::Ready
        );
        match self.server {
            Server::Missing => may_serve.then_some(Step::Start),
            Server::Running => (!self.on).then_some(Step::Stop),
            Server::BetweenTries => (!may_serve).then_some(Step::Stop),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVED: Facts = Facts {
        on: true,
        run_by_hand: false,
        signed_in: true,
        allowed: true,
        trusted: true,
        online: true,
        server: Server::Running,
    };

    #[test]
    fn a_folder_that_may_serve_gets_a_server() {
        let missing = Facts {
            server: Server::Missing,
            ..SERVED
        };
        assert_eq!(missing.step(), Some(Step::Start));
        assert_eq!(SERVED.step(), None);
        assert_eq!(SERVED.standing(), Standing::Ready);
        for held_back in [
            Facts {
                on: false,
                ..missing
            },
            Facts {
                run_by_hand: true,
                ..missing
            },
            Facts {
                signed_in: false,
                ..missing
            },
            Facts {
                allowed: false,
                ..missing
            },
            Facts {
                trusted: false,
                ..missing
            },
        ] {
            assert_eq!(held_back.step(), None, "{held_back:?}");
        }
    }

    #[test]
    fn a_running_server_ends_only_when_its_folder_is_off() {
        let signed_out = Facts {
            signed_in: false,
            ..SERVED
        };
        assert_eq!(signed_out.step(), None);
        let off = Facts {
            on: false,
            ..SERVED
        };
        assert_eq!(off.step(), Some(Step::Stop));
    }

    #[test]
    fn a_server_that_can_only_fail_stops_trying() {
        let trying = Facts {
            server: Server::BetweenTries,
            ..SERVED
        };
        assert_eq!(trying.step(), None);
        assert_eq!(
            Facts {
                online: false,
                ..trying
            }
            .step(),
            None
        );
        assert_eq!(
            Facts {
                signed_in: false,
                ..trying
            }
            .step(),
            Some(Step::Stop)
        );
        assert_eq!(
            Facts {
                run_by_hand: true,
                ..trying
            }
            .step(),
            Some(Step::Stop)
        );
    }
}

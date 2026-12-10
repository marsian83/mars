use std::collections::BTreeMap;

use mars_install_proto::PROTO;
use mars_install_proto::ROLES;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;

use super::ConnId;

#[derive(Default)]
pub(super) struct Sessions {
    greeted: BTreeMap<ConnId, bool>,
    controller: Option<ConnId>,
    held_recovery_key: Option<Secret>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Greeting {
    Welcome { controls: bool },
    Refused(RequestRefusal),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Handover {
    Moved { from: Option<ConnId> },
    Refused(RequestRefusal),
}

impl Sessions {
    pub(super) fn join(&mut self, conn: ConnId) {
        self.greeted.insert(conn, false);
    }

    pub(super) fn leave(&mut self, conn: ConnId) {
        self.greeted.remove(&conn);
        if self.controller == Some(conn) {
            self.controller = None;
        }
    }

    pub(super) fn hello(&mut self, conn: ConnId, proto: u32, role: &str) -> Greeting {
        if proto != PROTO {
            return Greeting::Refused(RequestRefusal::ProtoMismatch { engine: PROTO });
        }
        if !ROLES.contains(&role) {
            return Greeting::Refused(RequestRefusal::UnknownRole {
                role: role.to_owned(),
            });
        }
        let Some(greeted) = self.greeted.get_mut(&conn) else {
            return Greeting::Refused(RequestRefusal::HelloFirst);
        };
        *greeted = true;
        if self.controller.is_none() {
            self.controller = Some(conn);
        }
        Greeting::Welcome {
            controls: self.controller == Some(conn),
        }
    }

    pub(super) fn take_control(&mut self, conn: ConnId) -> Handover {
        if !self.is_greeted(conn) {
            return Handover::Refused(RequestRefusal::HelloFirst);
        }
        let from = self.controller.replace(conn).filter(|from| *from != conn);
        Handover::Moved { from }
    }

    pub(super) fn may_command(&self, conn: ConnId) -> Result<(), RequestRefusal> {
        if !self.is_greeted(conn) {
            return Err(RequestRefusal::HelloFirst);
        }
        if self.controller != Some(conn) {
            return Err(RequestRefusal::NotController);
        }
        Ok(())
    }

    #[must_use]
    pub(super) fn is_greeted(&self, conn: ConnId) -> bool {
        self.greeted.get(&conn).copied().unwrap_or_default()
    }

    pub(super) fn greeted(&self) -> impl Iterator<Item = ConnId> {
        self.greeted
            .iter()
            .filter(|(_, greeted)| **greeted)
            .map(|(conn, _)| *conn)
    }

    #[must_use]
    pub(super) fn controller(&self) -> Option<ConnId> {
        self.controller
    }

    pub(super) fn hand_recovery_key(&mut self, key: Secret) -> Option<(ConnId, Secret)> {
        match self.controller {
            Some(controller) => Some((controller, key)),
            None => {
                self.held_recovery_key = Some(key);
                None
            }
        }
    }

    pub(super) fn take_held_recovery_key(&mut self) -> Option<(ConnId, Secret)> {
        let controller = self.controller?;
        let key = self.held_recovery_key.take()?;
        Some((controller, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: ConnId = ConnId(1);
    const BOB: ConnId = ConnId(2);

    fn joined(conns: &[ConnId]) -> Sessions {
        let mut sessions = Sessions::default();
        for conn in conns {
            sessions.join(*conn);
        }
        sessions
    }

    #[test]
    fn the_first_greeted_connection_controls_and_later_ones_watch() {
        let mut sessions = joined(&[ALICE, BOB]);
        assert_eq!(sessions.may_command(ALICE), Err(RequestRefusal::HelloFirst));
        assert_eq!(
            sessions.hello(ALICE, PROTO, "gui"),
            Greeting::Welcome { controls: true }
        );
        assert_eq!(
            sessions.hello(BOB, PROTO, "text"),
            Greeting::Welcome { controls: false }
        );
        assert_eq!(sessions.may_command(ALICE), Ok(()));
        assert_eq!(
            sessions.may_command(BOB),
            Err(RequestRefusal::NotController)
        );
        assert_eq!(sessions.greeted().collect::<Vec<_>>(), [ALICE, BOB]);
    }

    #[test]
    fn take_control_moves_it_and_names_who_lost_it() {
        let mut sessions = joined(&[ALICE, BOB]);
        sessions.hello(ALICE, PROTO, "gui");
        sessions.hello(BOB, PROTO, "text");
        assert_eq!(
            sessions.take_control(BOB),
            Handover::Moved { from: Some(ALICE) }
        );
        assert_eq!(
            sessions.may_command(ALICE),
            Err(RequestRefusal::NotController)
        );
        assert_eq!(sessions.may_command(BOB), Ok(()));
        assert_eq!(sessions.take_control(BOB), Handover::Moved { from: None });
    }

    #[test]
    fn nobody_controls_after_the_controller_leaves_until_someone_takes_it() {
        let mut sessions = joined(&[ALICE, BOB]);
        sessions.hello(ALICE, PROTO, "gui");
        sessions.hello(BOB, PROTO, "text");
        sessions.leave(ALICE);
        assert_eq!(sessions.controller(), None);
        assert_eq!(
            sessions.may_command(BOB),
            Err(RequestRefusal::NotController)
        );
        sessions.take_control(BOB);
        assert_eq!(sessions.controller(), Some(BOB));
    }

    #[test]
    fn a_hello_with_another_proto_or_an_unknown_role_is_refused() {
        let mut sessions = joined(&[ALICE]);
        assert_eq!(
            sessions.hello(ALICE, PROTO + 1, "gui"),
            Greeting::Refused(RequestRefusal::ProtoMismatch { engine: PROTO })
        );
        assert_eq!(
            sessions.hello(ALICE, PROTO, "robot"),
            Greeting::Refused(RequestRefusal::UnknownRole {
                role: "robot".to_owned()
            })
        );
        assert!(!sessions.is_greeted(ALICE));
        assert_eq!(
            sessions.take_control(ALICE),
            Handover::Refused(RequestRefusal::HelloFirst)
        );
    }

    #[test]
    fn a_recovery_key_waits_for_a_controller_and_is_handed_over_once() {
        let mut sessions = joined(&[ALICE]);
        assert!(
            sessions
                .hand_recovery_key(Secret::new("key".to_owned()))
                .is_none()
        );
        assert!(sessions.take_held_recovery_key().is_none());
        sessions.hello(ALICE, PROTO, "gui");
        let (to, key) = sessions.take_held_recovery_key().unwrap();
        assert_eq!((to, key.expose()), (ALICE, "key"));
        assert!(sessions.take_held_recovery_key().is_none());
    }
}

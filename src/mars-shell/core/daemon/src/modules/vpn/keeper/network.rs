use super::super::error::VpnError;
use super::super::model::Files;
use super::super::state_file::Changes;
use super::super::tunnel::Started;

pub(crate) const ICON: &str = "network-vpn-symbolic";
pub(crate) const ICON_DISCONNECTED: &str = "network-vpn-disconnected-symbolic";
pub(crate) const ICON_ACQUIRING: &str = "network-vpn-acquiring-symbolic";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Urgency {
    Normal,
    Critical,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Traffic {
    pub received: i64,
    pub sent: i64,
}

pub(crate) trait Network {
    fn mono(&self) -> f64;
    fn now(&self) -> f64;
    fn files(&mut self) -> Files;
    fn current_wifi(&mut self) -> Option<String>;
    fn save_state(&mut self, changes: Changes);
    fn connect(&mut self, name: &str, started: Started) -> Result<(), VpnError>;
    fn connect_to(&mut self, key: &str, started: Started) -> Result<(), VpnError>;
    fn disconnect(&mut self) -> Result<(), VpnError>;
    fn restart(&mut self, name: &str) -> Result<(), VpnError>;
    fn wg_error(&mut self, name: &str, fallback: VpnError) -> VpnError;
    fn raise_killswitch(&mut self, name: &str);
    fn lower_killswitches(&mut self);
    fn switch_lan(&mut self, on: bool);
    fn bypassed(&mut self, name: &str) -> bool;
    fn traffic(&mut self, name: &str) -> Traffic;
    fn notify(&mut self, title: &str, body: &str, icon: &str, urgency: Urgency);
    fn log(&mut self, msg: &str);
}

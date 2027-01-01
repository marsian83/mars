pub struct Adapter;
#[zbus::interface(name = "org.bluez.Adapter1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }
}

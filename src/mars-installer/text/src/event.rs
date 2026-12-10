use mars_install_proto::EngineMsg;

use crate::input::Key;
use crate::wifi::WifiNews;

pub(crate) enum Event {
    Key(Key),
    Resized,
    Engine(EngineMsg),
    EngineLost,
    Wifi(WifiNews),
}

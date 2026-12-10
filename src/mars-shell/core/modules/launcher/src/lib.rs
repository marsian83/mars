use mars_core_kit::{args, hub, mailbox, module, options, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    #[cfg(test)]
    use mars_core_bluetooth::modules::bluetooth;
    use mars_core_display::modules::display;
    use mars_core_hypr::modules::hypr;
    use mars_core_settings::modules::settings;
    use mars_core_welcome::modules::welcome;
    #[cfg(test)]
    use mars_core_wifi::modules::wifi;

    pub mod launcher;
}

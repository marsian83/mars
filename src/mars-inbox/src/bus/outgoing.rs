#[derive(Clone, Copy)]
pub(crate) struct MailReply<'a> {
    pub(crate) message: &'a str,
    pub(crate) text: &'a str,
    pub(crate) everyone: bool,
    pub(crate) files: &'a [String],
}

#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    pub(crate) latitude: f64,
    pub(crate) longitude: f64,
    pub(crate) name: &'a str,
    pub(crate) address: &'a str,
}

impl Place<'_> {
    pub(crate) fn on_earth(&self) -> bool {
        (-90.0..=90.0).contains(&self.latitude) && (-180.0..=180.0).contains(&self.longitude)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ReplyFile<'a> {
    pub(crate) parent: &'a str,
    pub(crate) path: &'a str,
    pub(crate) caption: &'a str,
}

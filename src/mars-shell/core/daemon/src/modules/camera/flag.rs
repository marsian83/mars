use super::snapshot::CameraKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Flag {
    Mirror,
    Effects,
    Framing,
}

impl Flag {
    pub(super) const ALL: [Flag; 3] = [Flag::Mirror, Flag::Effects, Flag::Framing];

    #[must_use]
    pub(super) const fn key(self) -> &'static str {
        match self {
            Flag::Mirror => "mirror",
            Flag::Effects => "effects",
            Flag::Framing => "framing",
        }
    }

    #[must_use]
    pub(super) const fn cores_default(self) -> Option<bool> {
        match self {
            Flag::Mirror => Some(false),
            Flag::Effects | Flag::Framing => None,
        }
    }

    #[must_use]
    pub(super) fn unchosen(self, kind: CameraKind) -> bool {
        match self {
            Flag::Mirror => false,
            Flag::Effects => kind != CameraKind::Usb,
            Flag::Framing => kind == CameraKind::Builtin,
        }
    }
}

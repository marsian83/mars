pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property var byPurpose: ({
        passphrase: {
            headline: "GnuPG needs your passphrase",
            placeholder: "Passphrase",
            button: "Unlock"
        },
        pin: {
            headline: "GnuPG needs your PIN",
            placeholder: "PIN",
            again: "Confirm PIN",
            mismatch: "The PINs don't match",
            button: "Unlock"
        },
        new: {
            headline: "Choose a GnuPG passphrase",
            placeholder: "New passphrase",
            again: "Confirm passphrase",
            mismatch: "The passphrases don't match",
            button: "Continue"
        },
        confirm: {
            headline: "GnuPG wants you to confirm",
            button: "OK"
        },
        message: {
            headline: "A message from GnuPG",
            button: "OK"
        }
    })
}

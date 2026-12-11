pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: preview

    property string kind: ""
    readonly property bool touching: kind === "touch"
    readonly property var request: gnupg[kind] ?? polkit

    readonly property var polkit: ({
        id: "",
        message: "Authentication is needed to run `/usr/bin/true' as the super user",
        program: "/usr/bin/true",
        action: "org.freedesktop.policykit.exec",
        requester: { app: "Ghostty", icon: "com.mitchellh.ghostty", process: "pkexec", pid: 4242, command: "pkexec /usr/bin/true" },
        phase: touching ? "touching" : "asking",
        ask: touching ? null : { text: "Password:", echo: false },
        touch: touching ? { misses: 0 } : null,
        failed: 0
    })

    readonly property string key: "\"Alice <alice@example.org>\"\n3072-bit RSA key, ID 0123456789ABCDEF,\ncreated 2026-01-02."
    readonly property var gnupg: ({
        gnupg: gnupgRequest("passphrase", `Please enter the passphrase to unlock the OpenPGP secret key:\n${key}`),
        pin: gnupgRequest("pin", "Please unlock the card\n\nNumber: 0000 00000000\nHolder: Alice"),
        new: gnupgRequest("new", "Please enter the passphrase to\nprotect your new key"),
        confirm: gnupgRequest("confirm", `Do you really want to permanently delete the OpenPGP secret key:\n${key}\n?`),
        message: gnupgRequest("message", "The card was removed.\n<b>Plain</b> <a href=\"https://example.org\">text</a>")
    })

    function gnupgRequest(purpose: string, message: string): var {
        const confirms = purpose === "confirm" || purpose === "message"
        return {
            id: "",
            source: "gnupg",
            purpose: purpose,
            message: message,
            requester: { app: "Ghostty", icon: "com.mitchellh.ghostty", process: "git", pid: 4242 },
            phase: "asking",
            ask: confirms ? null : { echo: false, new: purpose === "new" },
            confirm: confirms,
            failed: 0
        }
    }
}

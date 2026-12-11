pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: header

    required property var request
    required property var requester
    required property bool keyring
    required property string fixedHeadline
    readonly property bool opensKey: keyring || fixedHeadline !== ""
    readonly property string who: requester ? requester.app ?? requester.process : ""

    function headline(): string {
        if (!request)
            return ""
        if (fixedHeadline !== "")
            return fixedHeadline
        if (keyring) {
            const ring = request.keyring ? `the “${request.keyring}” keyring` : "a keyring"
            if (request.purpose === "create")
                return who !== "" ? `${who} wants to create ${ring}` : request.title ?? "New Keyring"
            if (request.purpose === "change")
                return who !== "" ? `${who} wants to change the password of ${ring}` : request.title ?? "Change Keyring Password"
            return who !== "" ? `${who} wants to unlock ${ring}` : request.title ?? "Unlock Keyring"
        }
        return who !== "" ? `${who} wants administrator access` : "Authentication Required"
    }

    function requesterGlyph(): string {
        if (!requester)
            return opensKey ? Tokens.glyphKey : Tokens.glyphLocked
        return requester.app ? Tokens.glyphApps : Tokens.glyphTerminal
    }

    Item {
        width: header.width
        height: Tokens.badgeLarge + Tokens.authBadgeBelow
        AppBadge {
            anchors.horizontalCenter: parent.horizontalCenter
            icon: header.requester ? header.requester.icon ?? "" : ""
            glyph: header.requesterGlyph()
            corner: header.requester ? (header.opensKey ? Tokens.glyphKey : Tokens.glyphAdmin) : ""
        }
    }
    Txt {
        width: header.width
        role: "headline"
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        text: header.headline()
    }
    Item { width: 1; height: Tokens.authLineGap }
    ScrollBox {
        id: message
        width: header.width
        maxHeight: Tokens.authMessageMax
        Txt {
            width: header.width
            role: "meta"
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            text: header.request ? header.request.message ?? "" : ""
            onTextChanged: message.toTop()
        }
    }
}

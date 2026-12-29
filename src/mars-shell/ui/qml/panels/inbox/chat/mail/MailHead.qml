pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: head

    required property var message
    required property ChatView chatView
    property bool open: true
    property bool hovered: false
    signal toggled()
    signal menuAsked(Item button)

    readonly property var mail: message.mail ?? ({})
    readonly property string sender: (mail.from ?? "") !== "" ? mail.from : "me"
    readonly property string address: mail.address ?? ""
    readonly property bool starred: !!mail.starred
    readonly property int files: (mail.attachments ?? []).length
    readonly property string firstWords: (message.text ?? "").split(/\s+/).join(" ").trim()
    readonly property string recipients: [(mail.to ?? "") !== "" ? `to ${mail.to}` : "",
                                          (mail.cc ?? "") !== "" ? `cc ${mail.cc}` : ""].filter(part => part !== "").join(" · ")
    readonly property string beside: open ? (address !== sender ? address : "") : firstWords

    implicitHeight: Math.max(face.height, words.implicitHeight)

    HoverHandler { enabled: head.open; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        enabled: head.open
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: head.toggled()
    }

    Avatar {
        id: face
        size: Tokens.faceM
        name: head.sender
        picture: head.message.avatar ?? ""
        ink: head.chatView.inkOf(head.message)
    }

    Column {
        id: words
        x: face.width + Tokens.pad
        width: tail.x - x - Tokens.gap
        anchors.verticalCenter: face.verticalCenter
        Row {
            width: parent.width
            spacing: Tokens.controlGap
            Txt {
                id: senderText
                width: Math.min(implicitWidth, parent.width)
                role: "strong"
                text: head.sender
                elide: Text.ElideRight
            }
            Txt {
                id: besideText
                anchors.baseline: senderText.baseline
                width: Math.max(0, parent.width - senderText.width - parent.spacing)
                visible: head.beside !== ""
                role: "sub"
                text: head.beside
                elide: head.open ? Text.ElideMiddle : Text.ElideRight
                TipHover { text: besideText.truncated && head.open ? head.address : "" }
            }
        }
        Txt {
            id: recipientsText
            width: parent.width
            visible: head.open && head.recipients !== ""
            role: "sub"
            text: head.recipients
            elide: Text.ElideRight
            TipHover { text: recipientsText.truncated ? head.recipients : "" }
        }
    }

    Row {
        id: tail
        anchors.right: parent.right
        anchors.verticalCenter: face.verticalCenter
        Row {
            id: filesMark
            anchors.verticalCenter: parent.verticalCenter
            visible: head.files > 0
            rightPadding: Tokens.controlGap
            spacing: Tokens.markGap / 2
            Glyph {
                anchors.verticalCenter: parent.verticalCenter
                text: Tokens.glyphAttach
                font.pixelSize: Tokens.secondary
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                visible: head.files > 1
                role: "caption"
                num: true
                text: head.files
            }
            TipHover { text: head.files === 1 ? "1 attachment" : `${head.files} attachments` }
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            rightPadding: Tokens.controlGap
            role: "caption"
            num: true
            text: head.mail.when ?? ""
        }
        RowActs {
            anchors.verticalCenter: parent.verticalCenter
            shown: head.hovered || head.starred
            Button {
                id: starButton
                kind: "icon"
                glyph: head.starred ? Tokens.glyphStar : Tokens.glyphStarred
                swap: GlyphSwap { among: [Tokens.glyphStar, Tokens.glyphStarred] }
                glyphColor: head.starred ? Theme.accent : "transparent"
                activeFocusOnTab: false
                onClicked: head.chatView.act("star", { message: head.message.id, starred: !head.starred }, null, null)
                tip: head.starred ? "Unstar" : "Star"
            }
        }
        Row {
            anchors.verticalCenter: parent.verticalCenter
            visible: head.open
            Button {
                id: originalButton
                visible: !!head.mail.original
                kind: "icon"
                glyph: Tokens.glyphOutward
                activeFocusOnTab: false
                onClicked: head.chatView.openOriginal(head.message)
                tip: "Open the original in the browser"
            }
            Button {
                id: moreButton
                kind: "icon"
                glyph: Tokens.glyphMore
                activeFocusOnTab: false
                onClicked: head.menuAsked(moreButton)
                tip: "More"
            }
        }
    }
}

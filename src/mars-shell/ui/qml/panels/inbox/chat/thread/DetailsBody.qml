pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: body

    required property ThreadDetails details
    required property Menu menu
    readonly property var info: details.known
    readonly property bool group: !!info.group
    readonly property bool channel: ["channel", "private"].includes(details.chatView.chat.kind ?? "")
    readonly property var lengths: info.lengths ?? []
    readonly property bool invites: group && !details.loading && !!info.can_invite
    readonly property string topic: channel ? info.about ?? "" : ""

    spacing: Tokens.messageGap
    bottomPadding: Tokens.cardPad

    Column {
        width: body.width
        topPadding: Tokens.messageGap
        bottomPadding: Tokens.pad
        Avatar {
            id: face
            objectName: "inbox.details.face"
            anchors.horizontalCenter: parent.horizontalCenter
            size: Tokens.faceXXL
            name: body.info.name ?? ""
            picture: body.info.picture ?? ""
            HoverHandler {
                enabled: face.picture !== ""
                cursorShape: Qt.PointingHandCursor
            }
            TapHandler {
                enabled: face.picture !== ""
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: body.details.viewFace()
            }
        }
        Txt {
            width: parent.width
            topPadding: Tokens.pad
            role: "headline"
            text: body.info.name ?? ""
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            maximumLineCount: Tokens.historyLines
        }
        Txt {
            visible: text !== ""
            width: parent.width
            role: "sub"
            num: true
            text: body.info.sub ?? ""
            horizontalAlignment: Text.AlignHCenter
        }
    }
    Txt {
        visible: body.details.loading || body.details.failed !== ""
        width: body.width
        role: "sub"
        text: body.details.failed !== "" ? body.details.failed : "Asking…"
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
    Header {
        visible: (body.info.about ?? "") !== "" && !body.channel
        first: true
        text: body.group ? "Description" : "About"
    }
    Group {
        visible: (body.info.about ?? "") !== "" && !body.channel
        width: body.width
        Txt {
            width: parent.width
            padding: Tokens.pad
            text: body.info.about ?? ""
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        }
    }
    Header {
        visible: body.channel && !body.details.loading
        text: "Topic"
    }
    Group {
        visible: body.channel && !body.details.loading
        width: body.width
        SettingsRow {
            id: topicRow
            objectName: "inbox.details.topic"
            lead: Tokens.glyphTopic
            title: body.topic !== "" ? body.topic : "Add a topic"
            titleColor: body.topic !== "" ? Theme.fg : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            tip: body.topic
            clickable: true
            onClicked: topicEdit.begin(body.topic)
        }
        SettingsRow {
            objectName: "inbox.details.add"
            lead: Tokens.glyphAddPerson
            title: "Add people…"
            clickable: true
            detail: Component { PeopleAdder { details: body.details } }
            onClicked: expanded = !expanded
        }
    }
    InlineEdit {
        id: topicEdit
        row: topicRow
        commit: text => {
            body.details.chatView.act("topic", { name: body.info.name ?? "", topic: text.trim() }, () => body.details.load(),
                                      () => topicEdit.resolve(""))
            return null
        }
    }
    Txt {
        visible: text !== ""
        width: body.width
        role: "sub"
        text: body.info.made ?? ""
        wrapMode: Text.Wrap
    }
    Group {
        visible: body.lengths.length > 0 || body.invites
        width: body.width
        SettingsRow {
            id: timer
            visible: body.lengths.length > 0
            title: "Disappearing messages"
            lead: Tokens.glyphDisappearing
            value: body.info.expiration_name ?? ""
            clickable: true
            onClicked: body.menu.under(timer, body.lengths.map(length => [
                length.name, () => body.details.change("set_expiration", { length: length.id }),
                ...(length.current ? ["current"] : [])]), "")
        }
        SettingsRow {
            visible: body.invites
            title: "Invite link"
            lead: Tokens.glyphLink
            sub: body.details.linkSaid
            indent: true
            clickable: true
            onClicked: body.details.copyLink()
        }
    }
    Header {
        visible: body.group && (body.info.members ?? []).length > 0
        text: "Members"
    }
    Group {
        visible: body.group && (body.info.members ?? []).length > 0
        width: body.width
        Repeater {
            model: body.info.members ?? []
            delegate: DetailsMember {
                required property var modelData
                member: modelData
                availability: body.details.memberMarks[modelData.id] ?? modelData
                details: body.details
                menu: body.menu
                admin: !!body.info.admin
            }
        }
    }
    Group {
        visible: !body.details.loading && body.details.failed === ""
        width: body.width
        SettingsRow {
            id: end
            readonly property string who: body.info.name || "them"
            title: body.channel ? "Leave the channel…" : body.group ? "Leave the group…" : body.info.blocked ? "Unblock" : "Block…"
            lead: body.group ? Tokens.glyphLeave : Tokens.glyphBlock
            destructive: !(body.info.blocked && !body.group)
            clickable: true
            onClicked: {
                if (body.group || body.channel)
                    body.menu.confirm(end, "Leave", body.channel ? "Leave this channel?" : "Leave this group?", () => body.details.change("leave", {}))
                else if (body.info.blocked)
                    body.details.change("block", { blocked: false })
                else
                    body.menu.confirm(end, "Block", `Block ${who}?`, () => body.details.change("block", { blocked: true }))
            }
        }
    }
}

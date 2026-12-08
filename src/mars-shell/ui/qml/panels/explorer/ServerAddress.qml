pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: choosing

    property bool following: false
    readonly property string typed: field.text.trim()
    readonly property Topic servers: Topic { name: choosing.following ? "drives.servers" : "" }
    signal chosen(string address)

    function start(address: string): void {
        field.setText(address)
        field.focusField()
        field.selectAll()
    }

    spacing: Tokens.fieldGap

    Field {
        id: field
        objectName: "serverConnect.address"
        width: parent.width
        placeholder: "sftp://user@server/folder"
        onAccepted: {
            if (choosing.typed !== "")
                choosing.chosen(choosing.typed)
        }
    }
    Txt {
        width: parent.width
        role: "caption"
        wrapMode: Text.Wrap
        text: "Also smb://, ftp://, dav:// and davs://"
    }
    Column {
        width: parent.width
        visible: choosing.servers.list.length > 0

        Header {
            inset: Tokens.relatedGap
            text: "Recent"
        }
        Repeater {
            model: choosing.servers.list
            ListRow {
                id: server
                required property var modelData
                width: choosing.width
                padX: Tokens.relatedGap
                onClicked: choosing.chosen(modelData.uri)
                SideLabel {
                    glyph: Tokens.placeGlyph("network")
                    text: server.modelData.uri
                    GlyphButton {
                        visible: server.hovered
                        glyph: Tokens.glyphClose
                        glyphSize: Tokens.iconSize
                        tip: "Remove from Recent"
                        onClicked: Core.send("drives.forget_server", { uri: server.modelData.uri })
                    }
                }
            }
        }
    }
}

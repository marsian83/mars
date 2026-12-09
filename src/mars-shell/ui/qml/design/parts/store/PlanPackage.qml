pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: line

    required property var piece

    readonly property string versions: piece.held === true ? `${piece.to} skipped · ${piece.from} installed`
                                      : (piece.from ?? "") !== "" ? `${piece.from} → ${piece.to}` : piece.to ?? ""
    readonly property string why: piece.reason === "build_tool" ? "needed to build, removed after"
                                : piece.reason === "dependency" ? "needed by the app" : ""

    implicitHeight: Math.max(name.implicitHeight, downloadSize.implicitHeight)

    Txt {
        id: name
        width: line.width - (downloadSize.text !== "" ? downloadSize.implicitWidth + Tokens.gap : 0)
        role: "meta"
        num: true
        elide: Text.ElideRight
        text: [line.piece.name, line.versions, line.why].filter(part => part !== "").join(" · ")
    }
    Txt {
        id: downloadSize
        anchors.right: parent.right
        role: "caption"
        num: true
        text: (line.piece.download ?? 0) > 0 ? Format.bytes(line.piece.download) : ""
    }
}

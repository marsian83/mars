pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: show

    required property FileLook looked
    required property var file
    required property int size
    property real pictureRatio: 1
    property list<var> nearby: []
    property bool quick: false
    property bool live: true
    readonly property bool here: file !== null && looked.path !== "" && looked.path === (file?.path ?? "")
    readonly property string peek: here ? looked.peek : ""
    readonly property alias shownPicture: picture
    readonly property bool paged: quick && here && (looked.details?.kind ?? file?.kind) === "pdf" && !looked.packed
    readonly property FilePdf shownPdf: pdf.item as FilePdf
    readonly property string played: here && live && looked.plays ? looked.source : ""

    implicitWidth: size
    implicitHeight: played !== "" ? media.implicitHeight
                  : peek === "" ? picture.height
                  : quick ? size
                  : looked.markdown ? page.height
                  : text.implicitHeight

    onPlayedChanged: {
        media.source = ""
        if (played !== "")
            media.setSource(Qt.resolvedUrl("MediaLook.qml"), { path: played, file: show.file, size: show.size, autoplay: show.quick })
    }

    MouseArea {
        id: keepsOpenOnClick
        anchors.fill: show.peek !== "" ? wholeText : picture
        enabled: show.quick
        visible: picture.visible || wholeText.visible
        acceptedButtons: Qt.AllButtons
    }
    ZoomablePicture {
        id: picture
        anchors.horizontalCenter: parent.horizontalCenter
        width: show.size * Math.min(1, show.pictureRatio)
        height: show.size / Math.max(1, show.pictureRatio)
        enabled: show.quick
        ownsWheel: true
        visible: show.played === "" && show.peek === "" && !show.paged
        size: show.size
        depth: picture.zoom > 1 ? Tokens.viewerDeepest : 1
        nearby: show.live && !show.looked.packed ? show.nearby : []
        marksMissing: true
        file: show.looked.pictured(show.file) ?? ({})
    }
    Txt {
        id: text
        width: show.width
        visible: !show.quick && !show.looked.markdown && show.played === "" && show.peek !== ""
        mono: true
        role: "sub"
        wrapMode: Text.Wrap
        maximumLineCount: Tokens.pickerPeekLines
        elide: Text.ElideRight
        text: show.peek
    }
    ReadText {
        id: page
        width: show.width
        height: Math.min(contentHeight, Tokens.pickerPeekLines * pageLine.lineSpacing)
        clip: true
        enabled: false
        visible: !show.quick && show.looked.markdown && show.played === "" && show.peek !== ""
        shown: visible ? show.peek : ""
        markdown: true
        size: Tokens.secondary
        color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
    }
    FontMetrics {
        id: pageLine
        font: page.font
    }
    ScrollBox {
        id: wholeText
        width: show.width
        height: show.size
        visible: show.quick && show.played === "" && show.peek !== ""
        spacing: Tokens.iconGap
        ReadText {
            width: parent.width
            rightPadding: wholeText.indicatorRoom
            shown: wholeText.visible ? show.peek : ""
            markdown: show.looked.markdown
            size: Tokens.secondary
            font.family: markdown ? Tokens.fontText : Tokens.fontMono
            onLinkActivated: link => show.looked.openLink(link)
        }
        Txt {
            visible: show.looked.peekMore
            role: "caption"
            text: "Only the beginning of this file is shown"
        }
    }
    Loader {
        id: pdf
        anchors.horizontalCenter: parent.horizontalCenter
        width: picture.width
        height: picture.height
        active: show.paged
        sourceComponent: FilePdf {
            path: show.looked.path
            standIn: show.looked.page
        }
    }
    Loader {
        id: media
        width: show.width
        visible: show.played !== ""
    }
    Binding {
        target: media.item
        property: "size"
        value: show.size
        when: media.item !== null
    }
}

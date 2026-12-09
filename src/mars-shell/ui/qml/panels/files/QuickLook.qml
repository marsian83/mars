pragma ComponentBehavior: Bound
import QtQuick

Lightbox {
    id: look

    required property FileLook looked
    property var file: ({})
    property list<var> nearby: []
    readonly property bool lookedHere: showing && looked.path === (file.path ?? "")
    readonly property var details: lookedHere ? looked.details : null
    readonly property FilePdf pdf: fileShow.shownPdf
    readonly property string facts: [pdf && pdf.document.count > 1 ? `Page ${pdf.pages.current + 1} of ${pdf.document.count}` : "",
                                     details?.kind_text ?? Format.fileKind(file.kind ?? ""),
                                     file.size === null || file.size === undefined ? "" : Format.bytes(file.size),
                                     lookedHere ? looked.dimensions : ""]
                                    .filter(part => part !== "").join(" · ")

    property int size: Tokens.pickerQuickLook
    property real pictureRatio: 1

    bright: false

    function shape(): void {
        if (!details)
            return
        const ratio = pdf ? pdf.ratio : details.width && details.height && !looked.plays ? details.width / details.height : 0
        pictureRatio = ratio || 1
        size = ratio === 0 ? Tokens.pickerQuickLook : Math.max(Tokens.pickerQuickLook, Math.min(pdf ? Infinity : ownLongSide(), longSideFitting(ratio)))
    }
    function ownLongSide(): real {
        return Math.max(details.width, details.height) / Shell.devicePixelRatio(fileShow)
    }
    function longSideFitting(ratio: real): real {
        const widest = room.width * Tokens.pickerQuickLookOfOutput
        const tallest = room.height * Tokens.pickerQuickLookOfOutput - gap - caption.height
        return ratio >= 1 ? Math.min(widest, tallest * ratio) : Math.min(tallest, widest / ratio)
    }
    onDetailsChanged: shape()
    onRoomChanged: shape()
    readonly property real pdfRatio: pdf?.ratio ?? 0
    onPdfRatioChanged: shape()

    function show(chosen: var, source: Item): void {
        file = chosen
        open(source)
    }
    function swap(chosen: var): void {
        if (isOpen)
            file = chosen
    }
    function zoomedByKey(event: KeyEvent): bool {
        return fileShow.shownPicture.zoomedByKey(event)
    }

    FileShow {
        id: fileShow
        anchors.horizontalCenter: parent.horizontalCenter
        width: look.size
        looked: look.looked
        file: look.file
        nearby: look.nearby
        size: look.size
        pictureRatio: look.pictureRatio
        quick: true
        live: look.showing
    }
    Row {
        id: caption
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: Tokens.iconGap
        Txt {
            id: name
            role: "strong"
            width: Math.min(implicitWidth, look.size)
            elide: Text.ElideMiddle
            text: look.file.name ?? ""
        }
        Txt {
            anchors.baseline: name.baseline
            role: "sub"
            text: look.facts
        }
    }
}

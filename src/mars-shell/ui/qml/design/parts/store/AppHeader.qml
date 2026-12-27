pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: header

    required property string appId
    required property var app
    property url startIcon
    property string startGlyph
    property string startName
    property real innerX: Tokens.storeAppX
    property real innerWidth: width - 2 * Tokens.storeAppX
    property int roomAbove: Tokens.storeAppTop
    property bool landed: true
    signal installAsked(string id)
    signal removeAsked(string id)
    readonly property list<Item> parts: [picture, title, summary, button]

    readonly property int iconSize: 112
    readonly property int roomBelow: 28
    readonly property real bandEndArt: 0.3
    readonly property int noteMost: 280

    readonly property BrandArt brand: BrandArt { brand: header.app.brand ?? null }
    readonly property color ink: brand.exists ? brand.ink : Theme.fg
    readonly property bool installed: (app.installed ?? null) !== null && !button.busy
    readonly property string maintainer: app.aur?.maintainer ?? ""
    readonly property var row: ({ id: appId, state: app.state ?? "", desktop: app.desktop ?? null, extension: app.extension === true })

    implicitHeight: roomAbove + Math.max(picture.height, words.implicitHeight, actions.implicitHeight)
                    + (below.implicitHeight > 0 ? Tokens.gap + below.implicitHeight : 0) + roomBelow

    function askRemove(): void {
        confirm.ask(`Remove ${header.app.name ?? ""} from this computer?`, "Remove",
                    () => header.removeAsked(header.appId), () => remove.forceActiveFocus())
    }

    Rectangle {
        anchors.fill: parent
        visible: header.brand.exists
        gradient: Gradient {
            GradientStop { position: 0; color: header.brand.art }
            GradientStop { position: 1; color: Theme.mix(header.brand.art, Theme.bg, header.bandEndArt) }
        }
    }

    AppIcon {
        id: picture
        x: header.innerX
        y: header.roomAbove
        size: header.iconSize
        source: (header.app.icon ?? "") !== "" ? header.app.icon : header.startIcon
        glyph: Format.storeGlyph(header.app) || header.startGlyph
    }

    Column {
        id: words
        x: picture.x + picture.width + Tokens.storeAppHeadGap
        y: header.roomAbove
        width: Math.max(0, actions.x - Tokens.storeAppHeadGap - x)
        spacing: Tokens.controlGap

        Txt {
            id: title
            width: parent.width
            role: "display"
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: header.ink
            text: header.app.name ?? header.startName
        }
        Txt {
            id: summary
            width: parent.width
            visible: text !== ""
            role: "sub"
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: Theme.alpha(header.ink, Tokens.secondaryAlpha)
            text: header.app.summary ?? ""
        }
        ExtensionMark {
            visible: header.app.extension === true
            ink: header.ink
        }
        Txt {
            width: parent.width
            visible: header.maintainer !== ""
            role: "caption"
            elide: Text.ElideRight
            color: Theme.alpha(header.ink, Tokens.secondaryAlpha)
            text: header.app.aur?.out_of_date ? `Packaged by ${header.maintainer} · marked out of date`
                                              : `Packaged by ${header.maintainer}`
        }
    }

    Column {
        id: actions
        x: header.innerX + header.innerWidth - width
        y: header.roomAbove
        spacing: Tokens.controlGap

        Row {
            anchors.right: parent.right
            spacing: Tokens.gap

            Txt {
                anchors.verticalCenter: parent.verticalCenter
                visible: header.installed && header.app.part_of_mars === true && header.app.removable !== true
                role: "sub"
                color: Theme.alpha(header.ink, Tokens.secondaryAlpha)
                text: "Part of Mars"
            }
            Button {
                id: remove
                anchors.verticalCenter: parent.verticalCenter
                visible: header.installed && header.app.removable === true && !confirm.asking
                filled: true
                ink: header.ink
                text: "Remove"
                onClicked: header.askRemove()
            }
            AppButton {
                id: button
                width: header.installed ? pillWidth : implicitWidth
                visible: (header.app.button ?? null) !== null
                primary: true
                row: header.row
                blocked: header.app.button?.disabled ?? ""
                onInstallAsked: id => header.installAsked(id)
            }
        }
        Txt {
            anchors.right: parent.right
            width: Math.min(implicitWidth, header.noteMost)
            visible: text !== ""
            opacity: Tokens.reducedMotion ? 1 : captionShown.value
            role: "sub"
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignRight
            color: button.failure !== "" ? header.brand.dangerInk : Theme.alpha(header.ink, Tokens.secondaryAlpha)
            text: button.note !== "" ? button.note : header.app.button?.subtitle ?? ""
        }
        Loader {
            anchors.right: parent.right
            active: button.failure !== ""
            sourceComponent: FailureDetails {
                failure: button.job.error
                ink: header.ink
            }
        }
    }

    Spring {
        id: captionShown
        feel: Feels.fade
        target: header.landed ? 1 : 0
    }

    Column {
        id: below
        x: header.innerX
        y: header.roomAbove + Math.max(picture.height, words.implicitHeight, actions.implicitHeight) + Tokens.gap
        width: header.innerWidth
        spacing: Tokens.controlGap

        InlineConfirm {
            id: confirm
            width: parent.width
        }
    }
}

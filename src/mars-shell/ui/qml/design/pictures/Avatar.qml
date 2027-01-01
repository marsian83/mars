pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: avatar
    property string name
    property string picture
    property int pictureRound: 0
    property int size: 36
    property color ink: Theme.fg
    property string mark
    property bool markAtTop: false
    property bool markPops: false
    readonly property real lettersShare: 0.38
    readonly property real lettersAlpha: 0.8
    readonly property real markCentre: 0.853
    readonly property string letters: initials(name)

    implicitWidth: size
    implicitHeight: size

    function initials(words: string): string {
        const firsts = words.split(/\s+/).map(word => Array.from(word)[0] ?? "").filter(first => first.toUpperCase() !== first.toLowerCase())
        if (!firsts.length)
            return "#"
        return String(firsts[0] + (firsts[1] ?? "")).toUpperCase()
    }

    RoundedBox {
        anchors.fill: parent
        radius: width / 2
        visible: !photo.showing
        color: Theme.alpha(avatar.ink, Tokens.badgeAlpha)
        Text {
            anchors.centerIn: parent
            text: avatar.letters
            color: Theme.alpha(avatar.ink, avatar.lettersAlpha)
            font.family: Tokens.fontText
            font.weight: Font.DemiBold
            font.pixelSize: Math.round(avatar.size * avatar.lettersShare)
            renderType: Text.NativeRendering
        }
    }
    RoundImage {
        id: photo
        anchors.fill: parent
        radius: width / 2
        visible: avatar.picture !== ""
        source: avatar.picture !== "" && avatar.pictureRound > 0 ? `${Shell.fileUrl(avatar.picture)}?${avatar.pictureRound}` : Shell.fileUrl(avatar.picture)
    }
    AvailabilityMark {
        kind: avatar.mark
        face: avatar.size
        pops: avatar.markPops
        x: Math.round(avatar.size * avatar.markCentre - width / 2)
        y: Math.round(avatar.size * (avatar.markAtTop ? 1 - avatar.markCentre : avatar.markCentre) - height / 2)
    }
}

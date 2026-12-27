pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    property string ownText
    property string awakeBecause
    property string awakeIcon
    property int awakeMore: 0
    property int notifications: 0
    property list<string> apps: []
    readonly property string moreWords: awakeMore > 0 ? ` +${awakeMore} more` : ""
    readonly property string countWords: notifications === 0 ? "" : notifications === 1 ? "1 notification" : `${notifications} notifications`
    readonly property string awakeEnd: awakeBecause !== "" && countWords !== "" ? `${moreWords} · ` : moreWords
    readonly property bool hasLine: awakeBecause !== "" || countWords !== ""
}

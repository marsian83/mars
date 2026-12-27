import QtQuick

Item {
    id: pages
    property string mainName
    property string current: "main"
    property Page leavingPage: null
    readonly property Page currentPage: holder.children[0] as Page
    default property alias pageItems: holder.data
    function home(): void {}
    function enter(name: string): void {}
    function stepBack(): bool { return false }
    function startAt(name: string): void {}
    Item { id: holder; anchors.fill: parent }
}

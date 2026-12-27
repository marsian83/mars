pragma ComponentBehavior: Bound
import QtQuick

PickButton {
    id: cell

    required property Menu menu
    required property var optionsFor
    required property var act
    property alias inEffect: pick.inEffect
    readonly property var options: optionsFor(pick.shown)

    width: Tokens.pickColumn
    text: options.find(option => option[1] === pick.shown)?.[0] ?? ""
    onOpened: offer(menu, menu.picks(options, pick.shown, picked => pick.choose(picked, cell.act)))

    HeldPick { id: pick }
}

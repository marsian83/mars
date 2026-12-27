pragma ComponentBehavior: Bound
import QtQuick

Topic {
    id: told

    required property bool following
    property string colour: "yellow"
    property FlashWash wash: FlashWash {}

    name: following && Core.catalog.indexOf("accessibility.flash") >= 0 ? "accessibility.flash" : ""
    onEvent: (name, data) => {
        colour = data.colour
        wash.ask()
    }
}

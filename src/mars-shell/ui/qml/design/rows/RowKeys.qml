pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: keys

    required property RoundedBox around
    required property string label
    property int role: Accessible.Button
    property bool chosen: false
    property bool folds: false
    property bool unfolded: false
    signal activated()

    activeFocusOnTab: true
    Accessible.role: keys.role
    Accessible.name: keys.label
    Accessible.checkable: keys.role === Accessible.RadioButton
    Accessible.checked: keys.chosen
    Accessible.expandable: keys.folds
    Accessible.expanded: keys.unfolded
    Accessible.onPressAction: keys.activated()
    Keys.onPressed: event => {
        if (!ListKeys.activates(event))
            return
        event.accepted = true
        keys.activated()
    }

    FocusRing {
        parent: keys.around.parent
        visible: keys.activeFocus
        around: keys.around
        cornerRadius: keys.around.topLeftRadius
        z: 1
    }
}

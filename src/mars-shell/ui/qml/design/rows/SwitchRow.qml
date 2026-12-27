pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string key
    required property var values
    required property var act

    trail: Component {
        Switch {
            checked: !!row.values[row.key]
            act: (on, done) => row.act({ [row.key]: on }, done)
        }
    }
}

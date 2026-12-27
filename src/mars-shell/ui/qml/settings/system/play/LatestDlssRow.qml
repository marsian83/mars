pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property PictureRows rows

    nested: rows.nested
    nestedInset: rows.nestedInset
    title: "Latest DLSS"
    sub: restarting.shown ? "Restarting Steam"
       : rows.onLinux ? "Not for the Linux version of a game" : "Better picture in games with DLSS. Leave it off for online games."
    busy: restarting.shown
    enabled: !rows.onLinux
    trail: Component {
        Switch {
            checked: row.rows.picture.latest_dlss
            act: (on, done) => row.rows.changes.choose(row.rows.game, "latest_dlss", on, done)
        }
    }

    Pending { id: restarting; active: row.rows.changes.restartsFor(row.rows.game, "latest_dlss") }
}

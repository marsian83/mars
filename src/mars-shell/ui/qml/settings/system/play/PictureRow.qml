pragma ComponentBehavior: Bound
import QtQuick

SegmentedRow {
    id: row

    required property PictureRows rows
    required property string key
    required property string words
    readonly property bool installs: rows.changes.installTurns && rows.changes.installsFor(rows.game, key)
    readonly property bool failed: rows.changes.failedFor(rows.game, key)

    readonly property bool restarts: restarting.shown || restarting.active && rows.changes.restarting?.installed === true

    nested: rows.nested
    nestedInset: rows.nestedInset
    act: (value, done) => rows.changes.choose(rows.game, key, value, done)
    busy: installs || restarts
    sub: restarts ? "Restarting Steam" : installs ? rows.changes.installWords : failed ? rows.changes.failed.error.msg ?? "" : words
    subError: failed
    subTrail: failed && (rows.changes.failed.error.lines ?? []).length > 0 ? details : null

    Pending { id: restarting; active: row.rows.changes.restartsFor(row.rows.game, row.key) }
    Component {
        id: details
        FailureDetails { failure: row.rows.changes.failed?.error ?? null }
    }
}

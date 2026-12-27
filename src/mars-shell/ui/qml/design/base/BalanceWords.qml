pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property real centreSnap: 0.04
    readonly property real shownAsCentre: 0.005

    function snapped(balance: real): real {
        return Math.abs(balance) < centreSnap ? 0 : rounded(balance)
    }
    function rounded(balance: real): real {
        return Math.round(balance * 100) / 100
    }
    function said(balance: real): string {
        if (Math.abs(balance) < shownAsCentre)
            return "Centre"
        return `${Math.round(Math.abs(balance) * 100)}% ${balance < 0 ? "left" : "right"}`
    }
}

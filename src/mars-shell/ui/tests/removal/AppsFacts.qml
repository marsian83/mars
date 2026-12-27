import QtQuick

Item {
    property var listed: []

    function appWith(id: string): var {
        return listed.find(app => app.id === id) ?? null
    }
}

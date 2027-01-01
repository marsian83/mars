pragma Singleton
import QtQuick

QtObject {
    function monotonic(): real { return Date.now() / 1000 }
}

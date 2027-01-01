import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

ScrollView {
    id: root
    property var bridge
    property string message: ""
    contentWidth: availableWidth
    clip: true

    function refresh() {
        message = "Public history unavailable."
        if (!bridge) return
        try {
            const reply = JSON.parse(bridge.call("getAuditTrail", []))
            if (reply.status === "indexed" && Array.isArray(reply.data))
                message = "Recent public transactions returned (up to 100) - " + reply.data.length
        } catch (_) { }
    }
    onBridgeChanged: refresh()

    ColumnLayout {
        width: root.availableWidth
        spacing: 12
        Label { text: "Supervisory committee"; font.bold: true; font.pixelSize: 18 }
        WalletRequest { bridge: root.bridge; Layout.fillWidth: true }
        Label { text: root.message; Layout.fillWidth: true; wrapMode: Text.Wrap }
        Button { text: "Refresh public history"; onClicked: root.refresh() }
    }
}

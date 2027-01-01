import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

Pane {
    width: 580
    height: 310
    property string roleName
    property string action
    signal decision(bool accepted)
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 24
        Label { text: "Transparent SACCO   /   Local pilot"; font.bold: true }
        Label { text: roleName; font.pixelSize: 22; textFormat: Text.PlainText }
        Label { text: action; font.pixelSize: 18; textFormat: Text.PlainText; wrapMode: Text.Wrap; Layout.fillWidth: true }
        Label { text: "Fictional accounts only. This records an action without moving money." }
        RowLayout {
            Button { objectName: "authorize"; text: "Sign in and authorize once"; onClicked: decision(true) }
            Button { objectName: "cancel"; text: "Cancel"; onClicked: decision(false) }
        }
    }
}

import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

GroupBox {
    id: panel
    objectName: "walletPanel"
    property var bridge
    property bool memberRead: false
    readonly property int delivered: bridge && bridge.walletOperation || 0
    readonly property bool matches: memberRead ? delivered === 4 : reporting ?
        delivered === operation.currentIndex + 2 : delivered === 1
    property bool reporting: false
    property string result: ""
    title: reporting ? "Grouped public totals" : memberRead ? "My records | View only" : "Private record | View only"

    function erase() {
        code.clear()
        result = ""
        expiry.stop()
    }
    onVisibleChanged: if (!visible) erase()
    Connections {
        target: Qt.application
        function onStateChanged() {
            if (Qt.application.state !== Qt.ApplicationActive) panel.erase()
        }
    }
    Timer { id: expiry; interval: 60000; onTriggered: panel.erase() }

    function submit() {
        if (delivered ? !matches : !code.acceptableInput) return
        const reference = code.text
        erase()
        const method = memberRead ? "readMemberRecord" : !reporting ? "inspectPrivateRecord" :
                       operation.currentIndex === 0 ? "freezeGroupedReport" : "settleGroupedReport"
        const unavailable = reporting ? "Outcome unknown. Check the wallet before retrying." : "Record unavailable."
        try {
            const reply = JSON.parse(bridge.call(method, delivered ? [] : [reference]))
            if (reporting)
                result = reply.status === "pending" && typeof reply.transaction === "string" && reply.transaction.length
                    ? operation.currentText + " pending. Check the wallet for confirmation before continuing." : unavailable
            else
                result = describe(reply)
        } catch (_) { result = unavailable }
        expiry.restart()
    }

    function describe(r) {
        function money(v) {
            if (typeof v !== "string" || !/^[0-9]{1,39}$/.test(v)) throw Error()
            return "UGX " + v
        }
        switch (r.kind) {
        case "balances": return "Savings " + money(r.savings) + " | Shares " + money(r.shares)
        case "deposit":
            if (["Savings", "ShareCapital"].indexOf(r.category) < 0 || typeof r.confirmed !== "boolean") break
            return (r.category === "Savings" ? "Savings " : "Share capital ") + money(r.amount) +
                    (r.confirmed ? " | Confirmed" : " | Unconfirmed")
        case "loan":
            if (["Applied","Approved","Rejected","Disbursed","Repaid"].indexOf(r.status) < 0) break
            return r.status + " | Principal " + money(r.principal) + " | Repaid " + money(r.repaid)
        case "disbursement": return "Loan paid out " + money(r.principal)
        case "repayment": return "Repayment " + money(r.amount)
        }
        return "Record unavailable."
    }

    ColumnLayout {
        width: parent.width
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: panel.delivered ? "Wallet request ready. One use only. Results clear after 60 seconds." : panel.reporting
                ? "Freeze locks the reporting period. After confirmation, settle publishes eligible savings, shares, loan payouts and repayments. Verify the period in the wallet first."
                : panel.memberRead ? "Use your one-time member wallet reference to view one record. Your wallet must approve. Clears after 60 seconds."
                : "Use a supervisor wallet reference for one record. The screen clears after 60 seconds."
        }
        ComboBox {
            id: operation
            objectName: "operation"
            visible: panel.reporting
            model: ["Freeze", "Settle"]
            onActivated: panel.erase()
        }
        TextField {
            id: code
            visible: !panel.delivered
            objectName: "reference"
            Layout.fillWidth: true
            placeholderText: "One-time wallet reference (64 lowercase hex characters)"
            echoMode: TextInput.Password
            passwordMaskDelay: 0
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
            validator: RegularExpressionValidator { regularExpression: /[0-9a-f]{64}/ }
            onTextChanged: if (text.length) { panel.result = ""; expiry.restart() }
        }
        RowLayout {
            Button {
                text: panel.reporting ? "Submit " + operation.currentText : "View record"
                objectName: "submit"
                enabled: !!panel.bridge && (panel.delivered ? panel.matches && !panel.result : code.acceptableInput)
                onClicked: panel.submit()
            }
            Button { text: "Clear"; objectName: "clear"; onClicked: panel.erase() }
        }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: panel.result
            visible: text.length > 0
        }
    }
}

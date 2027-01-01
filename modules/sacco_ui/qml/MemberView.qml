import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

ScrollView {
    id: root
    property var bridge
    property var totals: []
    clip: true
    contentWidth: availableWidth

    function refresh() {
        totals = []
        if (!bridge) return
        try {
            const reply = JSON.parse(bridge.call("getSacco", []))
            if (!reply.data || reply.status === "indexed_metadata_only" || reply.status === "error") return
            const s = reply.data.state || reply.data
            const values = [s.total_deposits_savings, s.total_deposits_share_capital,
                            s.total_loans_disbursed, s.total_loans_repaid, s.total_expenses]
            totals = values.map(function(v) {
                if (typeof v === "number" && !Number.isSafeInteger(v)) return "-"
                return (typeof v === "string" || typeof v === "number") && /^[0-9]{1,39}$/.test(String(v)) ? String(v) : "-"
            })
            if (totals.every(function(v) { return v === "-" })) totals = []
        } catch (_) { totals = [] }
    }
    onBridgeChanged: refresh()

    ColumnLayout {
        width: root.availableWidth
        spacing: 10
        WalletRequest { bridge: root.bridge; memberRead: true; Layout.fillWidth: true }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            text: qsTr("This pilot trusts one wallet operator. Use fictional records only. Under planned group custody, any custodian can read balances and two together can do anything the SACCO can do in the ledger.")
        }
        RowLayout {
            Label { text: "Public SACCO totals (UGX)"; font.bold: true; Layout.fillWidth: true }
            Button { text: "Refresh totals"; objectName: "refresh"; onClicked: root.refresh() }
        }
        Label { visible: !root.totals.length; text: "Totals unavailable. Check ledger setup and sync." }
        Repeater {
            model: root.totals
            delegate: RowLayout {
                Layout.fillWidth: true
                Label {
                    Layout.fillWidth: true
                    text: ["Savings", "Share capital", "Loans paid out", "Loan repayments", "Expenses"][index]
                }
                Label { text: modelData }
            }
        }
    }
}

"""Run with PySide6 Essentials. Uses fictional data and no network."""
import json
import os
from pathlib import Path

os.environ["QT_QPA_PLATFORM"] = "offscreen"
import PySide6
if os.name == "nt":
    import ctypes
    qt = Path(PySide6.__file__).parent
    libraries = [ctypes.WinDLL(str(qt / ("Qt6Quick" + name + ".dll")))
                 for name in ["Controls2Basic", "Controls2BasicStyleImpl", "Layouts"]]
from PySide6.QtQuickControls2 import QQuickStyle
from PySide6.QtCore import QObject, Slot, QUrl, QMetaObject
from PySide6.QtQuick import QQuickView
from PySide6.QtGui import QGuiApplication
from PySide6.QtTest import QTest


class Core(QObject):
    calls = []
    reply = {}

    @Slot(str, str, "QVariantList", result=str)
    def callModule(self, module, method, args):
        assert module == "sacco_core"
        self.calls.append(method)
        if method == "getStatus":
            return "Ready"
        if method == "getSacco":
            return json.dumps({"data": {"state": {"total_deposits_savings": "9007199254740993"}}})
        if method == "getAuditTrail":
            return json.dumps({"status": "indexed", "data": [{"private": "SECRET"}]})
        assert args == ["a" * 64]
        return json.dumps(self.reply)


app = QGuiApplication([])
QQuickStyle.setStyle("Basic")
view = QQuickView()
core = Core()
view.rootContext().setContextProperty("logos", core)
view.setSource(QUrl.fromLocalFile(str(Path(__file__).resolve().parents[1] / "qml/Main.qml")))
assert view.status() == QQuickView.Ready, [e.toString() for e in view.errors()]
view.show()
QTest.qWait(80)
root = view.rootObject()


def items(obj=root):
    yield obj
    for child in obj.childItems():
        yield from items(child)


def find(name):
    return next(i for i in items() if i.objectName() == name and i.isVisible())


def screen():
    return " ".join(str(i.property("text")) for i in items() if i.isVisible())


def switch(index):
    find("tabs").setProperty("currentIndex", index)
    QTest.qWait(40)


def request(method, reply, expected):
    core.reply = reply
    field = find("reference")
    field.setProperty("text", "a" * 63)
    assert not find("submit").isEnabled()
    field.setProperty("text", "a" * 64)
    assert find("submit").isEnabled()
    assert QMetaObject.invokeMethod(find("submit"), "clicked")
    assert core.calls[-1] == method and field.property("text") == ""
    assert expected in screen() and "SECRET" not in screen(), screen()
    assert not root.property("lastResult")
    print(method, expected)


assert "any custodian can read balances" in screen()
assert "two together can do anything the SACCO can do" in screen()
assert "9007199254740993" in screen() and sorted(core.calls) == ["getSacco", "getStatus"], (core.calls, screen())
print("Member opens with public totals only")
request("readMemberRecord", {"kind":"balances","savings":"123456","shares":"0"}, "Savings UGX 123456")
request("readMemberRecord", {"status":"error","error":"SECRET"}, "Record unavailable")
assert "123456" not in screen()
request("readMemberRecord", {"kind":"deposit","amount":"765432","category":"Savings","confirmed":True}, "Savings UGX 765432")
switch(1)
assert "765432" not in screen()
request("freezeGroupedReport", {"status": "pending", "transaction": "SECRET"}, "Freeze pending")
find("operation").setProperty("currentIndex", 1)
request("settleGroupedReport", {"status": "unknown", "error": "SECRET"}, "Outcome unknown")
request("settleGroupedReport", {"status": "pending", "transaction": "SECRET"}, "Settle pending")
switch(2)
assert "Submit" not in screen() and "Initialize" not in screen()
for reply, expected in [
    ({"kind": "balances", "savings": "123", "shares": "4"}, "Savings UGX 123"),
    ({"kind": "deposit", "amount": "2", "category": "Savings", "confirmed": False}, "Unconfirmed"),
    ({"kind": "loan", "principal": "42", "repaid": "3", "status": "Disbursed"}, "Repaid UGX 3"),
    ({"kind": "disbursement", "principal": "9"}, "Loan paid out UGX 9"),
    ({"kind": "repayment", "amount": "SECRET"}, "Record unavailable"),
    ({"error": "SECRET"}, "Record unavailable"),
    ({"kind": "repayment", "amount": "876"}, "Repayment UGX 876"),
]:
    request("inspectPrivateRecord", reply, expected)
QMetaObject.invokeMethod(find("clear"), "clicked")
assert "876" not in screen()
request("inspectPrivateRecord", reply, expected)
switch(0)
switch(2)
assert "876" not in screen()
print("Clear and role switch removed private result")
view.close()

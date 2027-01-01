"""Trusted child for a single wallet operation. No references cross into QML."""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from PySide6.QtCore import QObject, QTimer, QUrl, Slot, Qt
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

prepare = os.environ.get("SACCO_PREPARE")
frame = None if prepare else sys.stdin.buffer.readline(68)
op = int(prepare or frame[:1])
method = ["", "inspectPrivateRecord", "freezeGroupedReport", "settleGroupedReport", "readMemberRecord"][op]
testing = os.environ.get("SACCO_AUTO_TEST") == "1" and os.environ.get("QT_QPA_PLATFORM") == "offscreen"


class Bridge(QObject):
    response = None

    @Slot(str, str, "QVariantList", result=str)
    def callModule(self, module, name, args):
        global frame
        if name == "getStatus":
            return "Local pilot | One approved action"
        if module != "sacco_core" or name != method or args or self.response is not None:
            return "{}"
        if prepare:
            sys.stdout.buffer.write(bytes([1]))
            sys.stdout.buffer.flush()
            frame = sys.stdin.buffer.readline(68)
        if not frame or not re.fullmatch(rb"[1-4] [0-9a-f]{64}\n", frame) or int(frame[:1]) != op:
            return "{}"
        request, frame = frame, None
        call = subprocess.run([os.environ["SACCO_NATIVE_APP"]], input=request,
                              stdout=subprocess.PIPE, timeout=65, check=True)
        self.response = json.loads(call.stdout)
        QTimer.singleShot(100, verify)
        return json.dumps(self.response)


def item(name):
    return root.findChild(QObject, name)


def click():
    button = item("submit")
    center = button.mapToScene(button.boundingRect().center()).toPoint()
    QTest.mouseClick(view, Qt.LeftButton, Qt.NoModifier, center)


def verify():
    text = item("walletPanel").property("result")
    reply = bridge.response
    expected = {"balances": "Savings UGX " + str(reply.get("savings")),
                "deposit": "Savings UGX " + str(reply.get("amount"))}.get(reply.get("kind"))
    if not expected:
        expected = ("pending" if reply.get("status") == "pending" else
                    "Outcome unknown" if op in (2, 3) else "Record unavailable")
    if expected not in text or item("reference").property("visible") or view.grabWindow().isNull():
        app.exit(2)
        return
    print("Rendered wallet response for " + method, file=sys.stderr)
    if testing:
        app.quit()


app = QGuiApplication([])
bridge = Bridge()
view = QQuickView()
view.rootContext().setContextProperty("logos", bridge)
view.setSource(QUrl.fromLocalFile(str(Path(__file__).resolve().parent / "qml/Main.qml")))
root = view.rootObject()
root.setProperty("walletOperation", op)
root.setWidth(860)
root.setHeight(820)
view.resize(860, 820)
view.show()
item("tabs").setProperty("currentIndex", [0, 2, 1, 1, 0][op])
QTest.qWait(80)
if op == 3:
    item("operation").setProperty("currentIndex", 1)
if testing:
    QTimer.singleShot(180, click)
QTimer.singleShot(55000, app.quit)
rc = app.exec()
if rc or bridge.response is None:
    sys.exit(1)
print(json.dumps(bridge.response))

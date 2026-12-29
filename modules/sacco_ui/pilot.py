"""Single-request Qt wallet prompt for the isolated Linux pilot."""
import os
import subprocess
import sys
from pathlib import Path

from PySide6.QtCore import QObject, QUrl, Qt, QTimer
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

if os.environ.get("SACCO_UI_PILOT") != "1":
    sys.exit(1)
role, label, key = sys.argv[1:]
challenge = sys.stdin.buffer.read(33)
if len(challenge) != 32:
    sys.exit(1)
app = QGuiApplication([])
view = QQuickView()
view.setSource(QUrl.fromLocalFile(str(Path(__file__).resolve().parent / "qml/WalletReview.qml")))
root = view.rootObject()
root.setProperty("roleName", role)
root.setProperty("action", label)
approved = False


def decide(ok):
    global approved
    approved = ok
    app.quit()


root.decision.connect(decide)
view.show()
QTimer.singleShot(55000, app.quit)


def automate():
    button = root.findChild(QObject, "authorize")
    center = button.mapToScene(button.boundingRect().center()).toPoint()
    assert not view.grabWindow().isNull()
    QTest.mouseClick(view, Qt.LeftButton, Qt.NoModifier, center)


if os.environ.get("SACCO_AUTO_TEST") == "1" and os.environ.get("QT_QPA_PLATFORM") == "offscreen":
    QTimer.singleShot(250, automate)
app.exec()
if not approved:
    sys.exit(1)
agent = ["-U"] if key.endswith(".pub") else []
subprocess.run(["ssh-keygen", "-Y", "sign", "-q", *agent, "-f", key, "-n", "sacco-local-v1"],
               input=challenge, check=True, timeout=10)

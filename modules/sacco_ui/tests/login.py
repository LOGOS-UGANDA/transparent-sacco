"""Run via ssh-agent python3 modules/sacco_ui/tests/login.py. Uses disposable keys only."""
import os
import secrets
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

if not os.environ.get("SSH_AUTH_SOCK") or os.environ.get("SACCO_TEST_AGENT") != "isolated":
    sys.exit("Requires a fresh disposable ssh-agent")

with TemporaryDirectory() as directory:
    key = Path(directory) / "member"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key], check=True)
    public = key.with_suffix(".pub")
    allowed = key.with_suffix(".allowed")
    allowed.write_text("Member " + public.read_text())
    subprocess.run(["ssh-add", "-q", key], check=True)
    challenge = secrets.token_bytes(32)
    prompt = Path(__file__).resolve().parents[1] / "pilot.py"
    env = dict(os.environ, SACCO_UI_PILOT="1", SACCO_AUTO_TEST="1", QT_QPA_PLATFORM="offscreen")
    signature = subprocess.run([sys.executable, prompt, "Member", "Read balance", public],
                               input=challenge, capture_output=True, timeout=15, env=env, check=True).stdout
    signed = key.with_suffix(".sig")
    signed.write_bytes(signature)
    for role, data, expected in [("Member", challenge, True), ("Supervisor", challenge, False),
                                 ("Member", secrets.token_bytes(32), False)]:
        result = subprocess.run(["ssh-keygen", "-Y", "verify", "-q", "-f", allowed, "-I", role,
                                 "-n", "sacco-local-v1", "-s", signed], input=data, capture_output=True)
        assert (result.returncode == 0) == expected
    print("Enrolled signer accepted. Wrong role and replay against a new challenge denied.")

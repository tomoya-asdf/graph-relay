import json
import subprocess
import sys

payload = {"method": "GET", "path": "/me?$select=displayName"}
process = subprocess.run(
    [sys.argv[1], "request", "--non-interactive", "--body", "-"],
    input=json.dumps(payload), encoding="utf-8", capture_output=True, timeout=70
)
if process.returncode:
    raise SystemExit(json.loads(process.stderr)["error"]["message"])
print(json.loads(process.stdout)["displayName"])

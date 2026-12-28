r"""python examples/python/client.py C:\Tools\GraphRelay\grelay.exe [direct|host|rest]"""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "clients" / "python"))
from graphrelay import GraphRelayClient, GraphRelayError

if __name__ == "__main__":
    client = GraphRelayClient(sys.argv[1], mode=sys.argv[2] if len(sys.argv) > 2 else "direct")
    try:
        if not client.auth_status()["authenticated"]:
            raise SystemExit("Run grelay auth login --device-code first")
        me = client.get("/me", query={"$select": "displayName"})
        print(me["displayName"])
    except GraphRelayError as error:
        raise SystemExit(f"GraphRelay {error.code}: {error}") from None

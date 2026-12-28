"""Run after cargo build -p grelay-cli --bins --example mock."""
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "clients" / "python"))
from graphrelay import GraphRelayClient, GraphRelayError


class TestClient(unittest.TestCase):
    def test_cli_ipc_and_http(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            ext = ".exe" if os.name == "nt" else ""
            exe = base / ("grelay" + ext)
            worker = base / "runtime" / "powershell" / ("pwsh" + ext)
            home = base / "state"
            worker.parent.mkdir(parents=True)
            shutil.copy(ROOT / "target/debug" / exe.name, exe)
            shutil.copy(ROOT / "target/debug/examples" / ("mock" + ext), worker)
            for f in ["backend/worker.ps1", "backend/transport.ps1", "backend/transfer.ps1",
                      "modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1"]:
                (base / f).parent.mkdir(parents=True, exist_ok=True)
                (base / f).touch()

            def cli(*args):
                subprocess.run([exe, *args], check=True, capture_output=True,
                               env={**os.environ, "GRELAY_HOME": str(home)}, timeout=15)

            with socket.socket() as s:
                s.bind(("127.0.0.1", 0))
                port = s.getsockname()[1]
            cli("config", "set", "port", str(port))
            cli("auth", "login", "--profile", "work", "--device-code")
            (home / "clients.json").write_text(json.dumps({"reader": {"profile":"work","methods":["GET"],"paths":["/me"]}}))
            cli("api", "start")
            try:
                reader = GraphRelayClient(exe, mode="rest", client="reader", home=home, port=port)
                self.assertEqual(reader.get("/me")["name"], "日本語")
                for method, path in [("GET", "/me/messages"), ("POST", "/me"), ("GET", "/me?$expand=messages")]:
                    with self.assertRaises(GraphRelayError) as denied:
                        reader.request(method, path)
                    self.assertEqual(denied.exception.code, 3)
                local = GraphRelayClient(exe, mode="host", home=home, port=port, profile="work")
                self.assertEqual(len(list(local.delta("/items/delta", "items"))), 2)
                self.assertEqual(next(local.delta("/items/delta", "items"))["value"], ["changed"])
                data = base / "bytes.bin"
                local.download("/file", data)
                self.assertEqual(local.upload("/file", data)["upload"], "0061ff")
                for mode in ("direct", "host", "rest"):
                    with self.subTest(mode=mode):
                        client = GraphRelayClient(exe, profile="work", home=home, port=port, mode=mode)
                        status = client.auth_status()
                        self.assertTrue(status["authenticated"])
                        self.assertEqual(status["context"]["authType"], "Delegated")
                        self.assertIn("work", client.profiles()["profiles"])
                        self.assertEqual(client.get("/me")["name"], "日本語")
                        self.assertEqual(client.get("/page", all_pages=True)["value"], ["一", "二"])
                        self.assertEqual(client.get("/me", query={"a": "1 2"})["path"], "/me?a=1%202")
                        for method in ("post", "patch", "put"):
                            value = getattr(client, method)("/me", {"x": '日本語 " & | $'})
                            self.assertIn("日本語", value["body"])
                            self.assertEqual(value["method"], method.upper())
                        self.assertEqual(client.delete("/item")["method"], "DELETE")
                        with self.assertRaises(GraphRelayError) as failure:
                            client.get("/denied")
                        self.assertEqual(failure.exception.code, 3)
                        self.assertEqual(failure.exception.data["status"], 403)
                        with self.assertRaises(ValueError):
                            client.get("https://example.com/")
            finally:
                cli("host", "stop")
            with self.assertRaises(GraphRelayError):
                client.auth_status()


if __name__ == "__main__":
    unittest.main()

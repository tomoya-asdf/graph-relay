"""GraphRelay client for Python 3.10+. Only the standard library is required."""
from __future__ import annotations

import http.client
import json
import os
from pathlib import Path
import re
import subprocess
from typing import Any, Mapping
from urllib.parse import urlencode, quote


class GraphRelayError(Exception):
    """Relay failure. code uses the same categories as the CLI exit status."""

    def __init__(self, code: int, message: str, data: Any = None):
        super().__init__(message)
        self.code = code
        self.data = data

    @classmethod
    def from_response(cls, text: bytes, default: int) -> GraphRelayError:
        try:
            error = json.loads(text.strip().splitlines()[-1])["error"]
            return cls(int(error["code"]), error["message"], error.get("data"))
        except (ValueError, KeyError, IndexError, TypeError, AttributeError):
            return cls(default, "GraphRelay request failed")


def _home() -> Path:
    if "GRELAY_HOME" in os.environ:
        return Path(os.environ["GRELAY_HOME"])
    if os.name == "nt":
        return Path(os.environ["LOCALAPPDATA"]) / "GraphRelay"
    return Path.home() / ".graph-relay"


class GraphRelayClient:
    """Use the CLI (direct/host) or an explicitly enabled loopback REST API."""

    def __init__(
        self,
        executable: str | os.PathLike = "grelay",
        *,
        profile: str | None = None,
        mode: str = "direct",
        timeout: int = 60,
        port: int = 47651,
        home: str | os.PathLike | None = None,
    ):
        if mode not in ("direct", "host", "rest"):
            raise ValueError("mode must be direct, host or rest")
        if profile is not None and not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", profile):
            raise ValueError("invalid profile name")
        if type(timeout) is not int or not 1 <= timeout <= 3600:
            raise ValueError("timeout must be 1 to 3600 seconds")
        if type(port) is not int or not 1024 <= port <= 65535:
            raise ValueError("invalid port")
        self.executable = os.fspath(executable)
        self.mode = mode
        self.profile = profile
        self.port = port
        self.timeout = timeout
        self.home = _home() if home is None else Path(home)
        if not self.home.is_absolute():
            raise ValueError("home must be an absolute path")

    def _cli(self, args: list[str], body: bytes | None) -> bytes:
        command = [
            self.executable, *args, "--mode", self.mode,
            "--timeout", str(self.timeout), "--non-interactive",
        ]
        if self.profile:
            command.extend(["--profile", self.profile])
        try:
            response = subprocess.run(
                command, input=body or b"", capture_output=True, shell=False,
                timeout=self.timeout + 5,
                env={**os.environ, "GRELAY_HOME": str(self.home)},
            )
        except subprocess.TimeoutExpired:
            raise GraphRelayError(7, "Timeout. Check the operation before retrying.") from None
        except OSError as exc:
            raise GraphRelayError(5, "Cannot start GraphRelay CLI") from exc
        if response.returncode:
            raise GraphRelayError.from_response(response.stderr, response.returncode)
        return response.stdout

    def _rest(self, route: str, body: bytes | None) -> bytes:
        try:
            token = json.loads((self.home / "api-token.json").read_bytes())
        except (OSError, ValueError):
            raise GraphRelayError(6, "API key unavailable. Run grelay api start.") from None
        if not isinstance(token, str) or not re.fullmatch("[0-9a-f]{64}", token):
            raise GraphRelayError(6, "Invalid local API key")
        headers = {"Authorization": "Bearer " + token}
        if self.profile and route == "/v1/auth/status":
            headers["X-GraphRelay-Profile"] = self.profile
        if body is not None:
            headers["Content-Type"] = "application/json"
        # HTTPConnection does not follow redirects or consult proxy variables.
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=self.timeout)
        try:
            connection.request("GET" if body is None else "POST", route, body, headers)
            response = connection.getresponse()
            data = response.read(25 * 1024 * 1024 + 1)
            if len(data) > 25 * 1024 * 1024:
                raise GraphRelayError(5, "Oversized response")
            if response.status != 200:
                raise GraphRelayError.from_response(data, 6)
            return data
        except TimeoutError:
            raise GraphRelayError(7, "Timeout. Check the operation before retrying.") from None
        except (OSError, http.client.HTTPException):
            raise GraphRelayError(6, "GraphRelay API unavailable") from None
        finally:
            connection.close()

    def _call(self, command: list[str], route: str, params: dict | None = None) -> Any:
        body = None if params is None else json.dumps(
            params, ensure_ascii=False, allow_nan=False
        ).encode("utf-8")
        raw = self._rest(route, body) if self.mode == "rest" else self._cli(command, body)
        try:
            return json.loads(raw)
        except ValueError:
            raise GraphRelayError(5, "Invalid GraphRelay JSON response") from None

    def auth_status(self) -> dict:
        return self._call(["auth", "status"], "/v1/auth/status")

    def profiles(self) -> dict:
        return self._call(["profile", "list"], "/v1/profiles")

    def request(
        self, method: str, path: str, body: Any = None, *,
        query: Mapping | None = None, headers: Mapping | None = None,
        version: str = "v1.0", all_pages: bool = False,
    ) -> Any:
        method = method.upper()
        if method not in ("GET", "POST", "PATCH", "PUT", "DELETE"):
            raise ValueError("unsupported method")
        if not path.startswith("/") or path.startswith("//") or "\\" in path or "#" in path:
            raise ValueError("expected a relative Graph path")
        if query:
            path += ("&" if "?" in path else "?") + urlencode(query, doseq=True, quote_via=quote)
        params = {"method": method, "path": path, "version": version, "all": all_pages}
        if self.profile:
            params["profile"] = self.profile
        if body is not None:
            params["body"] = body
        if headers:
            params["headers"] = dict(headers)
        args = ["request", "--body", "-"]
        if method != "GET":
            args.append("--yes")
        return self._call(args, "/v1/graph/request", params)

    def get(self, path: str, **options) -> Any:
        return self.request("GET", path, **options)

    def post(self, path: str, body: Any = None, **options) -> Any:
        return self.request("POST", path, body, **options)

    def patch(self, path: str, body: Any, **options) -> Any:
        return self.request("PATCH", path, body, **options)

    def put(self, path: str, body: Any, **options) -> Any:
        return self.request("PUT", path, body, **options)

    def delete(self, path: str, **options) -> Any:
        return self.request("DELETE", path, **options)

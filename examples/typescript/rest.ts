import {readFile} from "node:fs/promises";
import {join} from "node:path";
import {homedir} from "node:os";
const dir = process.env.GRELAY_HOME ?? (process.platform === "win32"
  ? join(process.env.LOCALAPPDATA!, "GraphRelay") : join(homedir(), ".graph-relay"));
const token = JSON.parse(await readFile(join(dir, "api-token.json"), "utf8"));
const res = await fetch("http://127.0.0.1:47651/v1/graph/request", {
  method: "POST", redirect: "error", signal: AbortSignal.timeout(65000),
  headers: {Authorization: "Bearer " + token, "Content-Type": "application/json"},
  body: JSON.stringify({method: "GET", path: "/me"})
});
if (!res.ok) throw new Error("GraphRelay HTTP " + res.status);
console.log((await res.json()).displayName);

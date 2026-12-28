use grelay_core::{Error, J, Result, obj};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, Version,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    runtime::{Builder, Runtime},
    sync::{Notify, Semaphore, mpsc, oneshot},
    time::timeout,
};

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_BODY: usize = 1024 * 1024;

// HTTP の受信とプロファイル別の処理を分離する。
struct Job {
    op: &'static str,
    params: J,
    queued: Instant,
    reply: oneshot::Sender<Result<J>>,
}
struct Client {
    token: String,
    policy: J,
    path: PathBuf,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
fn clients(dir: &Path) -> Result<Vec<Client>> {
    let mut result = Vec::new();
    let rules = grelay_core::config::read(&dir.join("clients.json"), obj!())?;
    if rules.map()?.len() > 64 {
        return Err(Error::input("too many clients"));
    }
    for (name, rule) in rules.map()? {
        grelay_core::config::name(name)?;
        rule.only(&["profile", "methods", "paths"])?;
        grelay_core::config::name(rule["profile"].text()?)?;
        for m in rule["methods"].arr()? {
            if !matches!(m.s(), "GET" | "POST" | "PUT" | "DELETE" | "PATCH") {
                return Err(Error::input("invalid method"));
            }
        }
        for p in rule["paths"].arr()? {
            grelay_core::graph::path(p.text()?)?;
            if p.s().contains(['%', '$', '?']) {
                return Err(Error::input("literal resource path required"));
            }
        }
        let path = dir.join(format!("client-{}.json", grelay_core::config::key(name)));
        let token = crate::ipc::secret()?;
        crate::ipc::write_key(&path, &token)?;
        result.push(Client {
            token,
            path,
            policy: rule.clone(),
        });
    }
    Ok(result)
}
fn authorize(rule: &J, p: &mut J) -> Result<()> {
    grelay_core::graph::validate(p)?;
    if (p.has("profile") && p["profile"] != rule["profile"])
        || p["all"].yes()
        || p.has("headers") && !p["headers"].map()?.is_empty()
        || grelay_core::graph::version(p) != "v1.0"
        || !rule["methods"].arr()?.contains(&p["method"])
        || !rule["paths"].arr()?.contains(&p["path"])
    {
        return Err(Error::auth());
    }
    p.set("profile", rule["profile"].clone());
    Ok(())
}
struct Endpoint {
    clients: Vec<Client>,
    port: u16,
    token: String,
    sender: mpsc::Sender<Job>,
}
pub struct Api {
    _runtime: Runtime,
    jobs: mpsc::Receiver<Job>,
    path: PathBuf,
    pub port: u16,
}
impl Drop for Api {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
impl Api {
    pub fn start(dir: &Path, port: u16) -> Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, port)))?;
        let port = listener.local_addr()?.port();
        let (sender, jobs) = mpsc::channel(4);
        let token = crate::ipc::secret()?;
        let clients = clients(dir)?;
        let path = dir.join("api-token.json");
        crate::ipc::write_key(&path, &token)?;
        let endpoint = Arc::new(Endpoint {
            clients,
            port,
            token,
            sender,
        });
        runtime.spawn(accept(listener, endpoint));
        Ok(Self {
            _runtime: runtime,
            jobs,
            path,
            port,
        })
    }
    pub fn poll(&mut self, dir: &Path, pool: &mut crate::pool::Pool, timeout: u64) -> bool {
        let Ok(job) = self.jobs.try_recv() else {
            return false;
        };
        if job.reply.is_closed() || job.queued.elapsed() > Duration::from_secs(1) {
            let _ = job.reply.send(Err(Error::host()));
            return false;
        }
        if job.op == "health" {
            let _ = job.reply.send(Ok(obj!("ok"=>true)));
            return true;
        }
        let root = dir.to_owned();
        let _ = pool.submit(dir, job.params, move |engine, p| {
            if job.reply.is_closed() {
                return;
            }
            let result = if job.queued.elapsed() > Duration::from_secs(1) {
                Err(Error::host())
            } else {
                engine.execute(&root, job.op, p, timeout, &mut |_| {})
            };
            let _ = job.reply.send(result);
        });
        true
    }
}

async fn accept(listener: TcpListener, endpoint: Arc<Endpoint>) {
    let slots = Arc::new(Semaphore::new(16));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let endpoint = endpoint.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let ready = Arc::new(Notify::new());
            let signal = ready.clone();
            let service = service_fn(move |req| {
                let endpoint = endpoint.clone();
                let signal = signal.clone();
                async move {
                    let reply = response(handle(req, &endpoint).await);
                    signal.notify_one();
                    Ok::<_, Infallible>(reply)
                }
            });
            let mut builder = http1::Builder::new();
            builder
                .keep_alive(false)
                .max_buf_size(16384)
                .timer(TokioTimer::new())
                .header_read_timeout(READ_TIMEOUT);
            let conn = builder.serve_connection(TokioIo::new(stream), service);
            // 応答書き込みの期限は要求期限とは別に、Graph 処理の終了後から計測する。
            tokio::select! {
                _ = conn => {},
                _ = async {
                    ready.notified().await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                } => {},
            }
        });
    }
}

async fn handle(req: Request<Incoming>, api: &Endpoint) -> Result<J> {
    let auth = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or_default();
    let client = api.clients.iter().find(|c| {
        auth.len() == c.token.len()
            && auth
                .bytes()
                .zip(c.token.bytes())
                .fold(0u8, |v, (a, b)| v | (a ^ b))
                == 0
    });
    let (op, len, profile) = validate(&req, api.port, client.map_or(&api.token, |c| &c.token))?;
    if client.is_some() && !matches!(op, "graph" | "health") {
        return Err(Error::auth());
    }
    let params = if op == "graph" {
        let data = timeout(READ_TIMEOUT, Limited::new(req.into_body(), len).collect())
            .await
            .map_err(|_| Error::timeout())?
            .map_err(|_| Error::input("invalid body"))?
            .to_bytes();
        if data.len() != len {
            return Err(Error::input("truncated body"));
        }
        let mut v =
            J::parse(std::str::from_utf8(&data).map_err(|_| Error::input("expected utf8"))?)?;
        v.only(&[
            "method", "path", "profile", "headers", "body", "version", "all",
        ])?;
        if let Some(c) = client {
            authorize(&c.policy, &mut v)?;
        }
        v
    } else if let Some(name) = profile {
        obj!("profile"=>name)
    } else {
        obj!()
    };
    let (reply, result) = oneshot::channel();
    api.sender
        .try_send(Job {
            op,
            params,
            queued: Instant::now(),
            reply,
        })
        .map_err(|_| Error::host())?;
    result.await.map_err(|_| Error::host())?
}

fn response(result: Result<J>) -> Response<Full<Bytes>> {
    let (status, value) = match result {
        Ok(v) => (200, v),
        Err(e) => (
            match e.code {
                2 => 400,
                3 => 403,
                6 => 503,
                7 => 504,
                _ => 502,
            },
            obj!("error"=>e.json()),
        ),
    };
    Response::builder()
        .status(status)
        .header("content-type", "application/json; charset=utf-8")
        .header("cache-control", "no-store")
        .header("connection", "close")
        .header("x-content-type-options", "nosniff")
        .body(Full::new(Bytes::from(value.to_string())))
        .expect("static HTTP headers")
}

fn validate<B>(
    req: &Request<B>,
    port: u16,
    token: &str,
) -> Result<(&'static str, usize, Option<String>)> {
    let bad = || Error::input("invalid HTTP request");
    if req.version() != Version::HTTP_11
        || req.uri().authority().is_some()
        || req.uri().scheme().is_some()
        || req.uri().query().is_some()
    {
        return Err(bad());
    }
    let op = match (req.method().as_str(), req.uri().path()) {
        ("GET", "/health") => "health",
        ("GET", "/v1/auth/status") => "status",
        ("GET", "/v1/profiles") => "profiles",
        ("POST", "/v1/graph/request") => "graph",
        _ => return Err(bad()),
    };
    let h = req.headers();
    if h.keys().any(|name| {
        h.get_all(name).iter().count() != 1
            || !name
                .as_str()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) || h
        .values()
        .any(|v| v.to_str().is_err() || v.as_bytes().contains(&b'\t'))
    {
        return Err(bad());
    }
    let header = |name: &str| h.get(name).and_then(|v| v.to_str().ok());
    let expected = format!("Bearer {token}");
    let auth = header("authorization").unwrap_or_default();
    if header("host") != Some(format!("127.0.0.1:{port}").as_str())
        || [
            "origin",
            "transfer-encoding",
            "upgrade",
            "expect",
            "proxy-authorization",
            "sec-fetch-site",
        ]
        .iter()
        .any(|k| h.contains_key(*k))
        || auth.len() != expected.len()
        || auth
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |a, (b, c)| a | (b ^ c))
            != 0
    {
        return Err(Error::new(3, "forbidden"));
    }
    let len = header("content-length")
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| bad())?;
    if op == "graph" {
        if !(1..=MAX_BODY).contains(&len)
            || !header("content-type").is_some_and(|s| {
                s.split(';')
                    .next()
                    .unwrap()
                    .eq_ignore_ascii_case("application/json")
            })
        {
            return Err(bad());
        }
    } else if len != 0 {
        return Err(bad());
    }
    let profile = header("x-graphrelay-profile").map(str::to_owned);
    if profile.is_some() && op != "status" {
        return Err(bad());
    }
    Ok((op, len, profile))
}

#[test]
fn http_guards() {
    let build = || {
        Request::builder()
            .uri("/health")
            .header("host", "127.0.0.1:5000")
            .header("authorization", "Bearer secret")
    };
    let ok = build().body(()).unwrap();
    assert!(validate(&ok, 5000, "secret").is_ok());
    for (key, value) in [
        ("origin", "http://evil"),
        ("host", "evil"),
        ("transfer-encoding", "chunked"),
        ("content-length", "1"),
        ("authorization", "Bearer secret"),
        ("x-graphrelay-profile", "p"),
    ] {
        let request = build().header(key, value).body(()).unwrap();
        assert!(validate(&request, 5000, "secret").is_err());
    }
    assert!(build().header("X ", "y").body(()).is_err());
    assert!(validate(&ok, 5001, "secret").is_err());
    assert!(validate(&ok, 5000, "wrong").is_err());
    for path in ["/health?x", "http://example.org/health"] {
        assert!(validate(&build().uri(path).body(()).unwrap(), 5000, "secret").is_err());
    }
}

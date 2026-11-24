//! 测试用的 `crew serve` 客户端：在 Sandbox 里起 `crew serve --port 0 --no-open`，
//! 从 stdout 读地址，用 std 的 TcpStream 发原始 HTTP 请求（可以随意伪造 Host / Origin）。

use super::Sandbox;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdout, Stdio};
use std::time::Duration;

/// 运行中的 `crew serve`；析构时杀掉子进程并回收，测试失败也不会留下孤儿进程。
pub struct Serve {
    pub child: Child,
    pub stdout: BufReader<ChildStdout>,
    pub url: String,
    pub port: u16,
    pub token: String,
}

impl Serve {
    pub fn start(sb: &Sandbox) -> Serve {
        Serve::start_with(sb, &[], Stdio::null(), Stdio::null())
    }

    /// `crew serve --port 0 --no-open <extra…>`，stdin / stderr 由调用方决定
    /// （接管道时从 `child.stdin` / `child.stderr` 取）。
    pub fn start_with(sb: &Sandbox, extra: &[&str], stdin: Stdio, stderr: Stdio) -> Serve {
        let mut child = sb
            .command()
            .args(["serve", "--port", "0", "--no-open"])
            .args(extra)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .expect("启动 crew serve");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout 已接管道"));
        let mut line = String::new();
        stdout.read_line(&mut line).expect("读 crew serve 的地址行");
        let url = line.trim_end().to_owned();
        let rest = url
            .strip_prefix("http://127.0.0.1:")
            .unwrap_or_else(|| panic!("地址格式不对：{url:?}"));
        let (port, token) = rest.split_once("/?token=").expect("地址带 /?token=");
        Serve {
            port: port.parse().expect("端口是数字"),
            token: token.to_owned(),
            url,
            child,
            stdout,
        }
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// 带正确 Host 与 token 头的 GET。
    pub fn get(&self, path: &str) -> Response {
        let token = self.token.clone();
        self.request(
            "GET",
            path,
            &[("Host", &self.host()), ("X-Crew-Token", &token)],
        )
    }

    pub fn get_json(&self, path: &str) -> Value {
        let res = self.get(path);
        assert_eq!(res.status, 200, "GET {path}：{}", res.body);
        res.json()
    }

    /// 只带 `headers` 里的请求头（不自动加 Host），便于测拒绝路径。
    pub fn request(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> Response {
        self.send(method, path, headers, None)
    }

    /// 浏览器页面发出的写请求：Host、token、同源 Origin、`X-Crew-Request: 1`、JSON 体，
    /// 可选 `If-Match`。
    pub fn write(
        &self,
        method: &str,
        path: &str,
        body: &Value,
        if_match: Option<&str>,
    ) -> Response {
        let (host, token) = (self.host(), self.token.clone());
        let origin = format!("http://{host}");
        let mut headers = vec![
            ("Host", host.as_str()),
            ("X-Crew-Token", token.as_str()),
            ("Origin", origin.as_str()),
            ("X-Crew-Request", "1"),
            ("Content-Type", "application/json"),
        ];
        let quoted = if_match.map(|v| format!("\"{v}\""));
        if let Some(q) = &quoted {
            headers.push(("If-Match", q.as_str()));
        }
        self.send(method, path, &headers, Some(body.to_string().as_bytes()))
    }

    /// 发请求；`body` 给出时自动加 `Content-Length`。
    pub fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("连接 crew serve");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("设置读超时");
        let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(body) = body {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        let mut bytes = req.into_bytes();
        bytes.extend_from_slice(body.unwrap_or_default());
        stream.write_all(&bytes).expect("发请求");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("读响应");
        Response::parse(&raw)
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn parse(raw: &[u8]) -> Response {
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("响应有头和体");
        let head = std::str::from_utf8(&raw[..split]).expect("响应头是 UTF-8");
        let body = &raw[split + 4..];
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .expect("状态行");
        let headers: Vec<(String, String)> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
            .collect();
        // tiny_http 对 32 KiB 以上的响应体用分块传输（如 /app.js，CodeMirror 也在里面）。
        let chunked = headers
            .iter()
            .any(|(k, v)| k == "transfer-encoding" && v.eq_ignore_ascii_case("chunked"));
        let body = if chunked {
            dechunk(body)
        } else {
            body.to_vec()
        };
        let body = String::from_utf8(body).expect("响应体是 UTF-8");
        Response {
            status,
            headers,
            body,
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("响应不是 JSON：{e}\n{}", self.body))
    }

    /// 拒绝路径的统一形状：指定状态码，JSON 体带 error 和 hint。
    pub fn assert_rejected(&self, status: u16) {
        assert_eq!(self.status, status, "{}", self.body);
        let body = self.json();
        assert!(
            body["error"].as_str().is_some_and(|s| !s.is_empty()),
            "{body}"
        );
        assert!(
            body["hint"].as_str().is_some_and(|s| !s.is_empty()),
            "{body}"
        );
    }
}

/// 解码 `Transfer-Encoding: chunked` 的响应体（块大小是十六进制，块之间以 CRLF 分隔）。
/// 按字节处理：块边界可能落在多字节字符中间。
fn dechunk(mut rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let eol = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .expect("分块大小行");
        let line = std::str::from_utf8(&rest[..eol]).expect("分块大小行是 ASCII");
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .expect("分块大小是十六进制");
        let data = &rest[eol + 2..];
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&data[..size]);
        rest = data[size..]
            .strip_prefix(b"\r\n")
            .expect("分块以 CRLF 结尾");
    }
}

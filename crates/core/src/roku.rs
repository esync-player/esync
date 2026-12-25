//! Roku TVs: find them on the home network, install the visualizer channel
//! (needs developer mode), wake them and launch it.
//!
//! Everything is plain HTTP on the LAN: External Control Protocol (ECP) on
//! port 8060 for discovery, keys and launching, and the developer installer
//! on port 80 (Digest auth, user `rokudev`).

use crate::{Error, Result};
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

const ECP_PORT: u16 = 8060;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RokuDevice {
    pub ip: String,
    /// What the person named it, else the model.
    pub name: String,
    pub model: String,
    pub is_tv: bool,
    /// Developer mode is on (needed to install our channel).
    pub developer: bool,
    /// "PowerOn", "DisplayOff", "Ready", ...
    pub power: String,
}

/// Find Roku devices with SSDP, then ask each for its details.
pub fn discover(wait: Duration) -> Vec<RokuDevice> {
    let mut ips = Vec::new();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
        let msg = "M-SEARCH * HTTP/1.1\r\nHost: 239.255.255.250:1900\r\nMan: \"ssdp:discover\"\r\nMX: 1\r\nST: roku:ecp\r\n\r\n";
        let start = Instant::now();
        let mut sent = 0;
        let mut buf = [0u8; 2048];
        while start.elapsed() < wait {
            // A few sends: SSDP is UDP and can be dropped.
            if sent < 3 && start.elapsed() >= Duration::from_millis(400 * sent) {
                let _ = sock.send_to(msg.as_bytes(), "239.255.255.250:1900");
                sent += 1;
            }
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                let text = String::from_utf8_lossy(&buf[..n]);
                if text.to_ascii_lowercase().contains("roku:ecp") {
                    let ip = location_host(&text).unwrap_or_else(|| from.ip().to_string());
                    if !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
    }
    let mut out: Vec<RokuDevice> = ips.iter().filter_map(|ip| device_info(ip).ok()).collect();
    out.sort_by_key(|d| (!d.is_tv, d.name.clone()));
    out
}

fn location_host(ssdp: &str) -> Option<String> {
    let line = ssdp
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("location:"))?;
    let url = line.split_once(':')?.1.trim();
    let rest = url.strip_prefix("http://")?;
    Some(rest.split([':', '/']).next()?.to_string())
}

fn xml_field(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let i = xml.find(&open)? + open.len();
    let j = xml[i..].find("</")? + i;
    Some(unescape(xml[i..j].trim()))
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub fn device_info(ip: &str) -> Result<RokuDevice> {
    let r = http(
        ip,
        ECP_PORT,
        "GET",
        "/query/device-info",
        &[],
        &[],
        Duration::from_secs(3),
    )?;
    if r.status != 200 {
        return Err(Error::Other(format!("{ip} answered {}", r.status)));
    }
    let x = String::from_utf8_lossy(&r.body);
    let model = xml_field(&x, "friendly-model-name")
        .or_else(|| xml_field(&x, "model-name"))
        .unwrap_or_else(|| "Roku".into());
    let name = xml_field(&x, "user-device-name")
        .filter(|s| !s.is_empty())
        .or_else(|| xml_field(&x, "friendly-device-name"))
        .unwrap_or_else(|| model.clone());
    Ok(RokuDevice {
        ip: ip.to_string(),
        name,
        model,
        is_tv: xml_field(&x, "is-tv").as_deref() == Some("true"),
        developer: xml_field(&x, "developer-enabled").as_deref() == Some("true"),
        power: xml_field(&x, "power-mode").unwrap_or_default(),
    })
}

#[derive(Debug, Clone)]
pub struct MediaPlayer {
    /// "play", "pause", "buffer", "startup", "close", ...
    pub state: String,
    pub position_ms: Option<u64>,
    /// For live HLS: the segment playing now (its media sequence number)
    /// and how far into the TV's own playback it started, in ms. The
    /// TV's position counts from where it joined the stream, not from
    /// the stream's start; these say where that was.
    pub segment: Option<(u64, u64)>,
}

/// An attribute of the first `<tag ...>` element.
fn xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let i = xml.find(&format!("<{tag} "))?;
    let el = &xml[i..i + xml[i..].find('>')?];
    let key = format!(" {attr}=\"");
    let j = el.find(&key)? + key.len();
    Some(el[j..].split('"').next()?.to_string())
}

/// What the TV's video player is doing right now.
pub fn media_player(ip: &str) -> Result<MediaPlayer> {
    let r = http(ip, ECP_PORT, "GET", "/query/media-player", &[], &[], Duration::from_secs(2))?;
    let x = String::from_utf8_lossy(&r.body);
    let state = x.find("state=\"").map(|i| x[i + 7..].split('"').next().unwrap_or("").to_string()).unwrap_or_default();
    let position_ms = xml_field(&x, "position").and_then(|p| p.trim_end_matches("ms").trim().parse().ok());
    let segment = xml_attr(&x, "stream_segment", "media_sequence")
        .and_then(|q| q.parse().ok())
        .zip(xml_attr(&x, "stream_segment", "time").and_then(|t| t.parse().ok()));
    Ok(MediaPlayer { state, position_ms, segment })
}

/// Press a remote key (e.g. "PowerOn", "Home").
pub fn keypress(ip: &str, key: &str) -> Result<()> {
    let r = http(
        ip,
        ECP_PORT,
        "POST",
        &format!("/keypress/{key}"),
        &[],
        &[],
        Duration::from_secs(3),
    )?;
    match r.status {
        200..=299 => Ok(()),
        403 => Err(Error::Other(
            "The TV refused remote control. On the TV: Settings > System > Advanced system settings > Control by mobile apps > Network access > Enabled.".into(),
        )),
        s => Err(Error::Other(format!("The TV answered {s} to {key}"))),
    }
}

/// Wake the TV (if it's asleep) and open our channel, telling it where the
/// stream is.
pub fn wake_and_launch(ip: &str, server: &str) -> Result<()> {
    wake(ip)?;
    launch(ip, server)
}

/// Turn the TV on if it's asleep, and wait until it can open apps.
pub fn wake(ip: &str) -> Result<()> {
    let info = device_info(ip)?;
    if info.is_tv && info.power != "PowerOn" {
        keypress(ip, "PowerOn")?;
        // The TV takes a moment to come up before it will launch apps.
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(500));
            if device_info(ip).is_ok_and(|d| d.power == "PowerOn") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    Ok(())
}

/// Open our channel, telling it where the stream is.
pub fn launch(ip: &str, server: &str) -> Result<()> {
    let path = format!("/launch/dev?server={}", url_encode(server));
    let r = http(
        ip,
        ECP_PORT,
        "POST",
        &path,
        &[],
        &[],
        Duration::from_secs(5),
    )?;
    match r.status {
        200..=299 => Ok(()),
        403 => Err(Error::Other(
            "The TV refused to open the app. On the TV: Settings > System > Advanced system settings > Control by mobile apps > Network access > Enabled.".into(),
        )),
        404 => Err(Error::Other("The visualizer app isn't installed on the TV yet.".into())),
        s => Err(Error::Other(format!("The TV answered {s} when opening the app"))),
    }
}

/// Send a message to the channel that is open on the TV (ECP "input"):
/// it arrives there as an roInputEvent with these fields.
pub fn input(ip: &str, fields: &[(&str, &str)]) -> Result<()> {
    let q: Vec<String> = fields.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect();
    let r = http(ip, ECP_PORT, "POST", &format!("/input?{}", q.join("&")), &[], &[], Duration::from_secs(2))?;
    match r.status {
        200..=299 => Ok(()),
        s => Err(Error::Other(format!("The TV answered {s} to a message for the app"))),
    }
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The address of this PC on the network that reaches `target` (picks the
/// right adapter when there are several, e.g. a VPN).
pub fn local_ip_for(target: &str) -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect((target, ECP_PORT)).ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(a) if !a.ip().is_unspecified() => Some(*a.ip()),
        _ => None,
    }
}

/// Is this a home-network (or this PC's) address?
pub fn is_private(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| v4.is_private() || v4.is_loopback())
        }
    }
}

/// Send the channel to the TV's developer installer.
pub fn install(ip: &str, password: &str, zip: &[u8]) -> Result<String> {
    let boundary = format!(
        "----rbsync{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"mysubmit\"\r\n\r\nInstall\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"archive\"; filename=\"rbsync.zip\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(zip);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let ctype = format!("multipart/form-data; boundary={boundary}");
    let path = "/plugin_install";

    // An empty first request just to get the Digest challenge: the TV hangs
    // up on an unauthenticated upload before we could read its answer.
    let first = http(ip, 80, "POST", path, &[], &[], Duration::from_secs(10))?;
    let r = if first.status == 401 {
        let challenge = first.header("www-authenticate").ok_or_else(|| {
            Error::Other(
                "The TV's installer asked for a password in a way we don't understand.".into(),
            )
        })?;
        let auth = digest_auth("rokudev", password, "POST", path, challenge)?;
        http(
            ip,
            80,
            "POST",
            path,
            &[("Content-Type", &ctype), ("Authorization", &auth)],
            &body,
            Duration::from_secs(60),
        )?
    } else {
        first
    };
    if r.status == 401 {
        return Err(Error::Other(
            "The TV's developer password was wrong.".into(),
        ));
    }
    let text = String::from_utf8_lossy(&r.body);
    if text.contains("Install Success")
        || text.contains("Identical to previous version")
        || text.contains("Application Received")
    {
        return Ok(if text.contains("Identical") {
            "Already up to date".into()
        } else {
            "Installed".into()
        });
    }
    if r.status != 200 {
        return Err(Error::Other(format!(
            "The TV's installer answered {}",
            r.status
        )));
    }
    Err(Error::Other(format!(
        "The TV didn't accept the app: {}",
        installer_message(&text)
    )))
}

/// Pull the human-readable message out of the installer's HTML.
fn installer_message(html: &str) -> String {
    for key in ["Install Failure", "Failure", "Error"] {
        if let Some(i) = html.find(key) {
            let end = html[i..]
                .find(['<', '"', '\n'])
                .map_or(html.len(), |j| i + j);
            return html[i..end].trim().to_string();
        }
    }
    "no reason given".into()
}

fn digest_auth(user: &str, pass: &str, method: &str, uri: &str, challenge: &str) -> Result<String> {
    let cnonce = format!(
        "{:016x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
    );
    digest_auth_with(user, pass, method, uri, challenge, &cnonce)
}

fn digest_auth_with(
    user: &str,
    pass: &str,
    method: &str,
    uri: &str,
    challenge: &str,
    cnonce: &str,
) -> Result<String> {
    let c = challenge.trim();
    let params = c
        .strip_prefix("Digest")
        .ok_or_else(|| Error::Other("unsupported auth".into()))?;
    let get = |k: &str| -> Option<String> {
        let mut rest = params;
        while let Some(eq) = rest.find('=') {
            let name = rest[..eq].trim().trim_start_matches(',').trim();
            let after = &rest[eq + 1..];
            let (val, next) = if let Some(q) = after.strip_prefix('"') {
                let end = q.find('"')?;
                (&q[..end], &q[end + 1..])
            } else {
                let end = after.find(',').unwrap_or(after.len());
                (after[..end].trim(), &after[end..])
            };
            if name.eq_ignore_ascii_case(k) {
                return Some(val.to_string());
            }
            rest = next;
        }
        None
    };
    let realm = get("realm").unwrap_or_default();
    let nonce = get("nonce").ok_or_else(|| Error::Other("no nonce".into()))?;
    let qop = get("qop");
    let opaque = get("opaque");
    let h = |s: String| format!("{:x}", md5::compute(s.as_bytes()));
    let ha1 = h(format!("{user}:{realm}:{pass}"));
    let ha2 = h(format!("{method}:{uri}"));
    let mut out =
        format!("Digest username=\"{user}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\"");
    if qop
        .as_deref()
        .is_some_and(|q| q.split(',').any(|x| x.trim() == "auth"))
    {
        let resp = h(format!("{ha1}:{nonce}:00000001:{cnonce}:auth:{ha2}"));
        out += &format!(", qop=auth, nc=00000001, cnonce=\"{cnonce}\", response=\"{resp}\"");
    } else {
        out += &format!(", response=\"{}\"", h(format!("{ha1}:{nonce}:{ha2}")));
    }
    if let Some(o) = opaque {
        out += &format!(", opaque=\"{o}\"");
    }
    Ok(out)
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A tiny HTTP/1.1 client (one request per connection), enough for the
/// TV's two little web servers.
fn http(
    host: &str,
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<HttpResponse> {
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|_| Error::Other(format!("bad address {host}")))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| Error::Other(format!("Can't reach the TV at {host}: {e}")))?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    req += "\r\n";
    s.write_all(req.as_bytes())?;
    s.write_all(body)?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)?;
    parse_response(&raw)
}

fn parse_response(raw: &[u8]) -> Result<HttpResponse> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| Error::Other("bad HTTP response".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| Error::Other("bad HTTP status".into()))?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let mut body = raw[split + 4..].to_vec();
    if headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.eq_ignore_ascii_case("chunked")
    }) {
        body = dechunk(&body);
    }
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = b.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&b[..eol])
                .split(';')
                .next()
                .unwrap_or("")
                .trim(),
            16,
        )
        .unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = eol + 2;
        let end = (start + size).min(b.len());
        out.extend_from_slice(&b[start..end]);
        b = &b[(end + 2).min(b.len())..];
    }
    out
}

// ---- The channel itself ----

const MANIFEST: &str = include_str!("../roku/manifest");
const MAIN_BRS: &str = include_str!("../roku/source/main.brs");
const SCENE_XML: &str = include_str!("../roku/components/MainScene.xml");
const SCENE_BRS: &str = include_str!("../roku/components/MainScene.brs");
const TASK_XML: &str = include_str!("../roku/components/ControlTask.xml");

/// Build the channel zip. `server` (like `http://10.0.0.16:47810`) is baked
/// in as the fallback address; launches pass the current one.
pub fn channel_zip(server: &str, build: u32) -> Result<Vec<u8>> {
    use zip::write::SimpleFileOptions;
    let mut cur = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cur);
        let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let zerr = |e: zip::result::ZipError| Error::Other(e.to_string());
        let mut add = |name: &str, data: &[u8]| -> Result<()> {
            z.start_file(name, o).map_err(zerr)?;
            z.write_all(data)?;
            Ok(())
        };
        add(
            "manifest",
            MANIFEST.replace("@@BUILD@@", &build.to_string()).as_bytes(),
        )?;
        add(
            "source/main.brs",
            MAIN_BRS.replace("@@SERVER@@", server).as_bytes(),
        )?;
        add("components/MainScene.xml", SCENE_XML.as_bytes())?;
        add("components/MainScene.brs", SCENE_BRS.as_bytes())?;
        add("components/ControlTask.xml", TASK_XML.as_bytes())?;
        // eSync brand artwork: the crimson "e" mark on obsidian.
        add("images/icon_focus_hd.png", include_bytes!("../roku/images/icon_focus_hd.png"))?;
        add("images/icon_side_hd.png", include_bytes!("../roku/images/icon_side_hd.png"))?;
        add("images/icon_focus_fhd.png", include_bytes!("../roku/images/icon_focus_fhd.png"))?;
        add("images/icon_side_fhd.png", include_bytes!("../roku/images/icon_side_fhd.png"))?;
        add("images/splash_fhd.png", include_bytes!("../roku/images/splash_fhd.png"))?;
        z.finish().map_err(zerr)?;
    }
    Ok(cur.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_matches_rfc2617_example() {
        // RFC 2617 section 3.5.
        let ch = r#"Digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#;
        let a = digest_auth_with(
            "Mufasa",
            "Circle Of Life",
            "GET",
            "/dir/index.html",
            ch,
            "0a4f113b",
        )
        .unwrap();
        assert!(a.contains("realm=\"testrealm@host.com\""));
        assert!(a.contains("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""));
        assert!(
            a.contains("response=\"6629fae49393a05397450978507c4ef1\""),
            "{a}"
        );
    }

    #[test]
    fn parses_ssdp_and_responses() {
        let ssdp = "HTTP/1.1 200 OK\r\nCache-Control: max-age=3600\r\nST: roku:ecp\r\nLOCATION: http://10.0.0.71:8060/\r\nUSN: uuid:roku:ecp:X\r\n\r\n";
        assert_eq!(location_host(ssdp).as_deref(), Some("10.0.0.71"));
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let r = parse_response(raw).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"hello world");
        let x = "<device-info><user-device-name>Living Room</user-device-name><is-tv>true</is-tv><power-mode>DisplayOff</power-mode></device-info>";
        assert_eq!(
            xml_field(x, "user-device-name").as_deref(),
            Some("Living Room")
        );
        assert_eq!(xml_field(x, "power-mode").as_deref(), Some("DisplayOff"));
    }

    #[test]
    fn channel_zip_has_the_files_and_the_address() {
        let z = channel_zip("http://10.0.0.16:47810", 7).unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
        let mut main = String::new();
        a.by_name("source/main.brs")
            .unwrap()
            .read_to_string(&mut main)
            .unwrap();
        assert!(main.contains("\"http://10.0.0.16:47810\""));
        let mut m = String::new();
        a.by_name("manifest")
            .unwrap()
            .read_to_string(&mut m)
            .unwrap();
        assert!(m.contains("build_version=7"));
        assert!(a.by_name("images/icon_focus_fhd.png").is_ok());
    }
}

#[cfg(test)]
mod media_player_tests {
    use super::*;

    #[test]
    fn reads_the_live_segment() {
        let x = r#"<player error="false" state="play"><position>117039 ms</position><stream_segment bitrate="0" media_sequence="196" segment_type="mux" time="117009"/></player>"#;
        assert_eq!(xml_attr(x, "stream_segment", "media_sequence").as_deref(), Some("196"));
        assert_eq!(xml_attr(x, "stream_segment", "time").as_deref(), Some("117009"));
        assert_eq!(xml_attr(x, "stream_segment", "nope"), None);
    }
}

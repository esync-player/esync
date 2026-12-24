//! Signing in to Dropbox and OneDrive: their sign-in page opens in the
//! browser, and sends the browser back to eSync with a one-time code. On the
//! phone that's an address only eSync opens (dev.rbsync.app://oauth); on a
//! computer, a tiny web server eSync runs on the computer itself
//! (http://localhost:53682). eSync swaps the code for a long-lived sign-in
//! (PKCE: no app secret is built into eSync, which is how public apps are
//! meant to do it).

use super::{save_account, Account, Kind};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::AppHandle;

pub const PORT: u16 = 53682;
#[cfg(target_os = "android")]
pub const REDIRECT: &str = "dev.rbsync.app://oauth";
#[cfg(not(target_os = "android"))]
pub const REDIRECT: &str = "http://localhost:53682/";

/// A service's sign-in details.
pub struct Provider {
    pub kind: Kind,
    pub authorize: &'static str,
    pub token: &'static str,
    pub client_id: &'static str,
    /// Extra query for the sign-in page (scopes and such), already encoded.
    pub extra: &'static str,
    /// Extra fields for the token request.
    pub token_extra: &'static [(&'static str, &'static str)],
    /// Who signed in, from a fresh access token (to show in Settings).
    pub who: fn(&str) -> Option<String>,
    /// Where the sign-in page sends the answer, when it isn't [`REDIRECT`]
    /// (Google on an iPhone: an address made from eSync's client id).
    pub redirect: Option<fn() -> String>,
}

fn redirect_of(p: &Provider) -> String {
    p.redirect.map_or_else(|| REDIRECT.to_string(), |f| f())
}

struct Pending {
    provider: &'static Provider,
    state: String,
    verifier: String,
    started: Instant,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static LISTENING: AtomicBool = AtomicBool::new(false);
/// How the last sign-in went: None while waiting.
static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);

fn random(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).expect("the system gives random bytes");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// `n` random bytes, spelled in hex.
pub fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).expect("the system gives random bytes");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Start signing in; returns the page to open in the browser.
pub fn begin(app: &AppHandle, p: &'static Provider) -> Result<String, String> {
    if p.client_id.is_empty() {
        return Err(format!("This copy of eSync can't sign in to {} yet.", p.kind.label()));
    }
    let verifier = random(48);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random(16);
    let url = format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256&state={state}{}",
        p.authorize,
        super::enc(p.client_id),
        super::enc(&redirect_of(p)),
        p.extra
    );
    *PENDING.lock().unwrap() = Some(Pending { provider: p, state, verifier, started: Instant::now() });
    *RESULT.lock().unwrap() = None;
    if !cfg!(target_os = "android") && p.redirect.is_none() {
        listen(app)?;
    }
    Ok(url)
}

/// How the sign-in is going: None while waiting for the browser.
pub fn result() -> Option<Result<(), String>> {
    if PENDING.lock().unwrap().is_some() {
        return None;
    }
    RESULT.lock().unwrap().clone()
}

pub fn waiting() -> bool {
    PENDING.lock().unwrap().is_some()
}

fn listen(app: &AppHandle) -> Result<(), String> {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let mut servers = Vec::new();
    for addr in [format!("127.0.0.1:{PORT}"), format!("[::1]:{PORT}")] {
        if let Ok(s) = tiny_http::Server::http(&addr) {
            servers.push(Arc::new(s));
        }
    }
    if servers.is_empty() {
        LISTENING.store(false, Ordering::SeqCst);
        return Err(format!("eSync couldn't wait for the sign-in (port {PORT} is busy). Close other apps and try again."));
    }
    let done = Arc::new(AtomicBool::new(false));
    for s in servers {
        let (app, done) = (app.clone(), done.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                // Give up 10 minutes after the last sign-in started.
                let expired = PENDING.lock().unwrap().as_ref().is_none_or(|p| p.started.elapsed() > Duration::from_secs(600));
                if expired {
                    break;
                }
                let Ok(Some(req)) = s.recv_timeout(Duration::from_secs(1)) else { continue };
                if handle(&app, req) {
                    break;
                }
            }
            done.store(true, Ordering::SeqCst);
            LISTENING.store(false, Ordering::SeqCst);
            let mut p = PENDING.lock().unwrap();
            if p.as_ref().is_some_and(|p| p.started.elapsed() > Duration::from_secs(600)) {
                *p = None;
                *RESULT.lock().unwrap() = Some(Err("The sign-in took too long. Try again.".into()));
            }
        });
    }
    Ok(())
}

fn query(url: &str) -> std::collections::HashMap<String, String> {
    let q = url.split_once('?').map_or("", |x| x.1);
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

/// Decode percent-encoded URI path segments without converting `+` to a space.
pub fn percent_decode(s: &str) -> String {
    decode_inner(s, false)
}

pub fn decode(s: &str) -> String {
    decode_inner(s, true)
}

fn decode_inner(s: &str, plus_as_space: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' if plus_as_space => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn page(title: &str, text: &str) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let html = format!(
        "<!doctype html><meta name=viewport content='width=device-width'><title>eSync</title>\
         <body style='font-family:sans-serif;background:#140c0e;color:#f3e9eb;padding:2em;text-align:center'>\
         <h2 style='color:#e0475b'>{title}</h2><p>{text}</p></body>"
    );
    tiny_http::Response::from_string(html).with_header("Content-Type: text/html; charset=utf-8".parse::<tiny_http::Header>().expect("valid header"))
}

/// The sign-in page's answer, as the address it sent the browser to. Returns
/// None when it isn't the answer to the sign-in under way.
fn finish(app: &AppHandle, url: &str) -> Option<Result<(), String>> {
    let q = query(url);
    let state = q.get("state")?;
    let pending = {
        let mut g = PENDING.lock().unwrap();
        if g.as_ref().is_none_or(|p| &p.state != state) {
            return None;
        }
        g.take().expect("checked above")
    };
    let res = match (q.get("code"), q.get("error")) {
        (Some(code), _) => exchange(app, &pending, code),
        (None, Some(e)) if e == "access_denied" => Err("Sign-in was cancelled.".into()),
        (None, e) => Err(format!("{} didn't sign eSync in: {}", pending.provider.kind.label(), q.get("error_description").or(e).map_or("", |s| s.as_str()))),
    };
    *RESULT.lock().unwrap() = Some(res.clone());
    Some(res)
}

/// The phone: the browser handed eSync the sign-in page's answer.
#[allow(dead_code)]
pub fn answer(app: &AppHandle, url: &str) {
    if finish(app, url).is_none() {
        // The same answer can arrive twice: the first one's result stands.
        RESULT.lock().unwrap().get_or_insert_with(|| Err("That sign-in has expired. Try again.".into()));
    }
}

/// One visit to the local server. True when the sign-in is over.
fn handle(app: &AppHandle, req: tiny_http::Request) -> bool {
    if !req.url().contains("state=") {
        let _ = req.respond(tiny_http::Response::from_string("").with_status_code(404));
        return false;
    }
    let url = req.url().to_string();
    let _ = match finish(app, &url) {
        None => {
            let _ = req.respond(page("That sign-in has expired", "Go back to eSync and try again."));
            return false;
        }
        Some(Ok(())) => req.respond(page("eSync is signed in", "You can go back to eSync now.")),
        Some(Err(e)) => req.respond(page("eSync couldn't sign in", &e)),
    };
    true
}

fn exchange(app: &AppHandle, p: &Pending, code: &str) -> Result<(), String> {
    let pr = p.provider;
    let redirect = redirect_of(pr);
    let mut form: Vec<(&str, &str)> = vec![("grant_type", "authorization_code"), ("code", code), ("client_id", pr.client_id), ("redirect_uri", &redirect), ("code_verifier", &p.verifier)];
    form.extend_from_slice(pr.token_extra);
    let v = token_call(pr, &form)?;
    let refresh = v["refresh_token"].as_str().unwrap_or_default().to_string();
    if refresh.is_empty() {
        return Err(format!("{} didn't give eSync a lasting sign-in.", pr.kind.label()));
    }
    let who = v["access_token"].as_str().and_then(|t| (pr.who)(t)).unwrap_or_default();
    save_account(app, &Account { kind: pr.kind, refresh_token: refresh, who, ..Default::default() }).map_err(|e| e.to_string())
}

/// Ask the service's token address; the answer's JSON.
pub fn token_call(pr: &Provider, form: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    match ureq::post(pr.token).timeout(Duration::from_secs(30)).send_form(form) {
        Ok(r) => r.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, r)) => {
            let v: serde_json::Value = r.into_json().unwrap_or_default();
            let msg = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("").to_string();
            Err(format!("{} refused the sign-in ({code}). {msg}", pr.kind.label()).trim_end().to_string())
        }
        Err(e) => Err(format!("Couldn't reach {}: {e}", pr.kind.label())),
    }
}

/// A new access token from the long-lived sign-in: (token, seconds it lasts).
/// Services may hand out a new long-lived sign-in too; it is kept.
pub fn refresh(app: &AppHandle, pr: &Provider) -> Result<(String, u64), String> {
    let a = super::account(app);
    if a.refresh_token.is_empty() || a.kind != pr.kind {
        return Err(format!("eSync isn't signed in to {}. Sign in under Settings.", pr.kind.label()));
    }
    let mut form: Vec<(&str, &str)> = vec![("grant_type", "refresh_token"), ("refresh_token", &a.refresh_token), ("client_id", pr.client_id)];
    form.extend_from_slice(pr.token_extra);
    let v = token_call(pr, &form).map_err(|e| {
        if e.contains("(400)") || e.contains("(401)") {
            format!("{} signed eSync out. Sign in again under Settings.", pr.kind.label())
        } else {
            e
        }
    })?;
    if let Some(new) = v["refresh_token"].as_str().filter(|r| *r != a.refresh_token) {
        // Saving the account would also drop the service (and this token);
        // write the file but keep what's loaded.
        let mut b = a.clone();
        b.refresh_token = new.to_string();
        super::keep_refresh_token(app, &b);
    }
    let t = v["access_token"].as_str().ok_or("No access token in the answer.")?.to_string();
    Ok((t, v["expires_in"].as_u64().unwrap_or(3600)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes() {
        assert_eq!(super::decode("a%20b+c%2F"), "a b c/");
        assert_eq!(super::decode("100%"), "100%");
    }
}

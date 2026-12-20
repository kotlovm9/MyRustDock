use crate::{profile, shell::wide, tasks};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Networking::WinHttp::*,
    Security::Cryptography::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};
type Result<T> = std::result::Result<T, &'static str>;
const AUTH: &str = "Не удалось войти. Проверьте OAuth Desktop и подключите аккаунт заново.";
const NET: &str = "Не удалось связаться с Google. Проверьте сеть и обновите список.";
const STORE: &str = "Не удалось открыть защищённый профиль Google.";
const CONFIG: &str = "Нужен JSON клиента OAuth типа Desktop app из Google Cloud.";
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self> {
        if p.is_null() {
            Err(NET)
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn check(n: i32) -> Result<()> {
    if n == 0 {
        Err(NET)
    } else {
        Ok(())
    }
}
fn send(host: &str, method: &str, path: &str, headers: &str, body: &str) -> Result<Value> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("MyRustDock/1.0").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 5000, 8000, 10000, 12000))?;
        let connect = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            connect.0,
            wide(method).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
        ))?;
        let flags = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        check(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&flags as *const u32).cast(),
            4,
        ))?;
        let n = body.len() as u32;
        check(WinHttpSendRequest(
            req.0,
            wide(headers).as_ptr(),
            u32::MAX,
            if n == 0 { null() } else { body.as_ptr().cast() },
            n,
            n,
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0_u32;
        let mut len = 4;
        check(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ))?;
        match status {
            204 => return Ok(Value::Null),
            200..=299 => {}
            401 => return Err(AUTH),
            403 => {
                return Err("Проверьте доступ к Tasks API и список тестовых пользователей Google.")
            }
            404 => return Err("Список или задача удалены. Обновите календарь."),
            429 => return Err("Лимит Google. Повторите позже."),
            _ if host == "oauth2.googleapis.com" => return Err(AUTH),
            _ => return Err(NET),
        }
        read_body(&req)
    }
}
fn read_body(req: &Handle) -> Result<Value> {
    let mut data = vec![];
    let mut part = [0_u8; 8192];
    loop {
        let mut got = 0;
        check(unsafe { WinHttpReadData(req.0, part.as_mut_ptr().cast(), 8192, &mut got) })?;
        if got == 0 {
            break;
        }
        if data.len() + got as usize > 4_194_304 {
            return Err(NET);
        }
        data.extend_from_slice(&part[..got as usize]);
    }
    serde_json::from_slice(&data).map_err(|_| NET)
}
fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let raw = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &raw,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &raw,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(STORE);
        }
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(data)
    }
}
fn vault() -> Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or(STORE)?;
    Ok(PathBuf::from(root)
        .join("MyRustDock")
        .join("google-tasks.dpapi"))
}
fn save(v: &Value) -> Result<()> {
    let path = vault()?;
    let bytes = protect(v.to_string().as_bytes(), true)?;
    fs::create_dir_all(path.parent().ok_or(STORE)?).map_err(|_| STORE)?;
    profile::atomic_write(&path, &bytes).map_err(|_| STORE)
}
fn load() -> Result<Value> {
    let b = fs::read(vault()?).map_err(|_| STORE)?;
    serde_json::from_slice(&protect(&b, false)?).map_err(|_| STORE)
}
fn random() -> Result<String> {
    let mut bytes = [0; 32];
    if unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(AUTH);
    }
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn challenge(code: &str) -> Result<String> {
    let mut bytes = [0; 32];
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            code.as_ptr(),
            code.len() as u32,
            bytes.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err(AUTH);
    }
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", tasks::enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}
fn token(client: &Value, extra: &[(&str, &str)]) -> Result<Value> {
    let mut args = form(&[
        ("client_id", client["client_id"].as_str().ok_or(CONFIG)?),
        (
            "client_secret",
            client["client_secret"].as_str().ok_or(CONFIG)?,
        ),
    ]);
    args.push('&');
    args.push_str(&form(extra));
    send(
        "oauth2.googleapis.com",
        "POST",
        "/token",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        &args,
    )
}
fn accept(listener: TcpListener, state: &str) -> Result<String> {
    listener.set_nonblocking(true).map_err(|_| AUTH)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut line = String::new();
        use std::io::BufRead;
        if std::io::BufReader::new((&mut stream).take(8192))
            .read_line(&mut line)
            .is_err()
        {
            continue;
        }
        if !line.starts_with("GET /?") {
            continue;
        }
        let code = tasks::callback(&line, state);
        let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nMyRustDock - You can close this tab and reopen the calendar.");
        if code.is_ok() || line.contains(&format!("state={state}")) {
            return code.map_err(|_| AUTH);
        }
    }
    Err("Время входа истекло. Повторите подключение.")
}
fn login(file: &Path) -> Result<Value> {
    let mut content = Vec::new();
    fs::File::open(file)
        .map_err(|_| CONFIG)?
        .take(65536)
        .read_to_end(&mut content)
        .map_err(|_| CONFIG)?;
    let raw: Value = serde_json::from_slice(&content).map_err(|_| CONFIG)?;
    let c = &raw["installed"];
    let id = c["client_id"]
        .as_str()
        .filter(|v| v.ends_with(".apps.googleusercontent.com"))
        .ok_or(CONFIG)?;
    let secret = c["client_secret"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or(CONFIG)?;
    let code = random()?;
    let state = random()?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| AUTH)?;
    let redirect = format!("http://{}/", listener.local_addr().map_err(|_| AUTH)?);
    let query = form(&[
        ("client_id", id),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", "https://www.googleapis.com/auth/tasks"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", &state),
        ("code_challenge", &challenge(&code)?),
        ("code_challenge_method", "S256"),
    ]);
    let url = wide(&format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{query}"
    ));
    if unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize
        <= 32
    {
        return Err(AUTH);
    }
    let authorization = accept(listener, &state)?;
    let response = token(
        c,
        &[
            ("grant_type", "authorization_code"),
            ("code", &authorization),
            ("redirect_uri", &redirect),
            ("code_verifier", &code),
        ],
    )?;
    let refresh = response["refresh_token"].as_str().ok_or(AUTH)?;
    save(&json!({"client_id":id,"client_secret":secret,"refresh":refresh}))?;
    Ok(response)
}
fn access(file: Option<PathBuf>) -> Result<Value> {
    if let Some(path) = file {
        return login(&path);
    }
    let c = load()?;

    token(
        &c,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", c["refresh"].as_str().ok_or(AUTH)?),
        ],
    )
}
fn sync(cmd: Value, file: Option<PathBuf>) -> Result<Value> {
    if cmd["op"] == "forget" {
        if vault()?.exists() {
            fs::remove_file(vault()?).map_err(|_| STORE)?
        }
        return Ok(Value::Null);
    }
    if file.is_none() && !vault()?.exists() {
        return Ok(Value::Null);
    }
    let session = access(file)?;
    let bearer = session["access_token"]
        .as_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or(AUTH)?;
    let headers = format!(
        "Authorization: Bearer {bearer}\r\nContent-Type: application/json; charset=utf-8\r\n"
    );
    tasks::run(&cmd, |verb, path, body| {
        send(
            "tasks.googleapis.com",
            verb,
            &format!("/tasks/v1{path}"),
            &headers,
            &body.map(|v| v.to_string()).unwrap_or_default(),
        )
    })
}
#[derive(Default)]
pub struct Agenda {
    pub data: Value,
    pending: Option<Receiver<Result<Value>>>,
}
impl Agenda {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn start(&mut self, mut cmd: Value, file: Option<PathBuf>) {
        if self.busy() {
            return;
        }
        if cmd["op"] == "load" && cmd["list"].is_null() && file.is_none() {
            cmd["list"] = self.data["list"].clone();
        }
        if file.is_some() {
            self.data = Value::Null;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(sync(cmd, file));
        });
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let v = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return false,
            Err(_) => Err(NET),
        };
        self.pending = None;
        self.data = match v {
            Ok(model) => model,
            Err(e) => {
                let mut data = if self.data.is_object() {
                    self.data.take()
                } else {
                    json!({})
                };
                data["error"] = json!(e);
                data
            }
        };
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_tokens_round_trip() {
        let p = protect(b"local test", true).unwrap();
        assert_ne!(p, b"local test");
        assert_eq!(protect(&p, false).unwrap(), b"local test");
    }
    #[test]
    fn pkce_example() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}

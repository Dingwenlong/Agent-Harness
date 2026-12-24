use super::*;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::ptr::{null, null_mut};
use subtle::ConstantTimeEq;
use url::Url;

#[derive(ZeroizeOnDrop)]
pub(super) struct Flow {
    pub prior: Option<(String, String)>,
    host: String,
    pub redirect: String,
    state: String,
    pub nonce: String,
    pub verifier: String,
}

#[derive(ZeroizeOnDrop)]
pub(super) struct Reply {
    pub code: String,
    pub client_id: String,
}

fn random() -> Result<String> {
    let mut v = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut *v).map_err(|_| TEMP)?;
    Ok(URL_SAFE_NO_PAD.encode(v.as_slice()))
}

pub(super) fn bind(prior: Option<(&str, &str)>) -> Result<(TcpListener, Flow)> {
    use socket2::{Domain, Socket, Type};
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{setsockopt, SOL_SOCKET, SO_EXCLUSIVEADDRUSE};
    if prior.is_some_and(|(s, c)| !atom(s, 256) || !atom(c, 256) || c == DYNAMIC) {
        return Err(IDENTITY);
    }
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).map_err(|_| CALLBACK)?;
    let enabled = 1i32;
    // SAFETY: socket and integer remain valid throughout setsockopt.
    if unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            std::ptr::addr_of!(enabled).cast(),
            4,
        )
    } != 0
    {
        return Err(CALLBACK);
    }
    socket
        .bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())
        .map_err(|_| CALLBACK)?;
    socket.listen(4).map_err(|_| CALLBACK)?;
    socket.set_nonblocking(true).map_err(|_| CALLBACK)?;
    let listener: TcpListener = socket.into();
    let host = listener.local_addr().map_err(|_| CALLBACK)?.to_string();
    let redirect = format!("http://{host}/auth/callback");
    Ok((
        listener,
        Flow {
            prior: prior.map(|(s, c)| (s.to_owned(), c.to_owned())),
            host,
            redirect,
            state: random()?,
            nonce: random()?,
            verifier: random()?,
        },
    ))
}

pub(super) fn launch(target: &str) -> Result<()> {
    use windows_sys::Win32::{
        System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    if !target.starts_with(&format!("{AUTHORIZE}?")) || !atom(target, 2048) {
        return Err(CALLBACK);
    }
    let wide = Zeroizing::new(target.encode_utf16().chain([0]).collect::<Vec<_>>());
    // SAFETY: target is a fixed-origin HTTPS URL with encoded parameters. The
    // operation and file are NUL-terminated and live until ShellExecuteW returns.
    let result = unsafe {
        if CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        ) < 0
        {
            return Err(CALLBACK);
        }
        let r = ShellExecuteW(
            null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        CoUninitialize();
        r as isize
    };
    if result > 32 {
        Ok(())
    } else {
        Err(CALLBACK)
    }
}

fn component(raw: &str) -> Result<String> {
    let mut out = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let mut hex = || {
                    (bytes.next().ok_or(CALLBACK)? as char)
                        .to_digit(16)
                        .ok_or(CALLBACK)
                };
                out.push((hex()? * 16 + hex()?) as u8);
            }
            _ => out.push(b),
        }
    }
    let v = String::from_utf8(out).map_err(|_| CALLBACK)?;
    if v.chars().any(char::is_control) {
        return Err(CALLBACK);
    }
    Ok(v)
}

impl Flow {
    pub fn authorize(&self, host_id: &str, consent: bool) -> Result<Zeroizing<String>> {
        if !atom(host_id, 128) || !host_id.starts_with("urn:uuid:") {
            return Err(IDENTITY);
        }
        let mut url = Url::parse(AUTHORIZE).map_err(|_| CALLBACK)?;
        {
            let mut p = url.query_pairs_mut();
            p.append_pair("response_type", "code")
                .append_pair("resource", RESOURCE)
                .append_pair("scope", SCOPE)
                .append_pair("redirect_uri", &self.redirect)
                .append_pair("ext_agent_host_id", host_id)
                .append_pair("state", &self.state)
                .append_pair("nonce", &self.nonce)
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &digest(&self.verifier));
            if let Some((_, id)) = &self.prior {
                p.append_pair("client_id", id);
                if consent {
                    p.append_pair("prompt", "consent");
                }
            } else {
                p.append_pair("client_id", DYNAMIC)
                    .append_pair("agent_name_hint", "Centaurus");
            }
        }
        Ok(Zeroizing::new(url.into()))
    }

    fn parse(&self, request: &[u8]) -> Result<Reply> {
        if request.len() > 16 * 1024 || !request.is_ascii() {
            return Err(CALLBACK);
        }
        let text = std::str::from_utf8(request).map_err(|_| CALLBACK)?;
        let mut lines = text.strip_suffix("\r\n\r\n").ok_or(CALLBACK)?.split("\r\n");
        let query = lines
            .next()
            .and_then(|s| s.strip_prefix("GET /auth/callback?"))
            .and_then(|s| s.strip_suffix(" HTTP/1.1"))
            .ok_or(CALLBACK)?;
        if !atom(query, 8192) || query.contains('#') {
            return Err(CALLBACK);
        }
        let mut host = false;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(CALLBACK)?;
            if name.is_empty()
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || value.chars().any(char::is_control)
            {
                return Err(CALLBACK);
            }
            match name.to_ascii_lowercase().as_str() {
                "host" if !host && value.trim() == self.host => host = true,
                "host" | "transfer-encoding" | "content-length" | "forwarded" | "upgrade"
                | "expect" | "x-real-ip" => return Err(CALLBACK),
                n if n.starts_with("x-forwarded-") => return Err(CALLBACK),
                _ => {}
            }
        }
        if !host {
            return Err(CALLBACK);
        }
        let mut vals = HashMap::new();
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=').ok_or(CALLBACK)?;
            let k = component(k)?;
            if !matches!(
                k.as_str(),
                "code"
                    | "state"
                    | "client_id"
                    | "scope"
                    | "iss"
                    | "error"
                    | "error_description"
                    | "error_uri"
            ) || vals.insert(k, component(v)?).is_some()
            {
                return Err(CALLBACK);
            }
        }
        if vals.get("iss").is_some_and(|v| v != ISSUER)
            || !bool::from(
                vals.get("state")
                    .ok_or(CALLBACK)?
                    .as_bytes()
                    .ct_eq(self.state.as_bytes()),
            )
        {
            return Err(CALLBACK);
        }
        if let Some(e) = vals.get("error") {
            if vals.contains_key("code") || !atom(e, 256) {
                return Err(CALLBACK);
            }
            return Err(if e == "access_denied" {
                CANCELLED
            } else {
                "ERR_PLAN_UNAVAILABLE"
            });
        }
        if vals.contains_key("error_description") || vals.contains_key("error_uri") {
            return Err(CALLBACK);
        }
        let code = vals.remove("code").ok_or(CALLBACK)?;
        let prior = self.prior.as_ref().map(|p| &p.1);
        let client_id = vals
            .remove("client_id")
            .or_else(|| prior.cloned())
            .ok_or(CALLBACK)?;
        if !atom(&code, 4096)
            || !atom(&client_id, 256)
            || client_id == DYNAMIC
            || prior.is_some_and(|p| p != &client_id)
        {
            return Err(CALLBACK);
        }
        Ok(Reply { code, client_id })
    }

    pub fn receive(
        &self,
        listener: TcpListener,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<Reply> {
        let mut clients = Vec::new();
        loop {
            check(cancel, deadline)?;
            if clients.len() < 4 {
                match listener.accept() {
                    Ok((stream, peer)) if peer.ip() == Ipv4Addr::LOCALHOST => {
                        stream.set_nonblocking(true).map_err(|_| CALLBACK)?;
                        clients.push((stream, Instant::now(), Zeroizing::new(Vec::<u8>::new())));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => return Err(CALLBACK),
                }
            }
            for i in (0..clients.len()).rev() {
                let (stream, since, buf) = &mut clients[i];
                let mut chunk = Zeroizing::new([0u8; 4096]);
                let reply = if since.elapsed() >= Duration::from_secs(3) {
                    Err(CALLBACK)
                } else {
                    match stream.read(&mut *chunk) {
                        Ok(0) => Err(CALLBACK),
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.len() < 16 * 1024 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                continue;
                            }
                            self.parse(buf)
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                        Err(_) => Err(CALLBACK),
                    }
                };
                check(cancel, deadline)?;
                let (mut stream, _, _) = clients.swap_remove(i);
                if matches!(reply, Err(CALLBACK)) {
                    respond(&mut stream, false);
                    continue;
                }
                drop(listener);
                drop(clients);
                respond(&mut stream, true);
                return reply;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn respond(stream: &mut TcpStream, accepted: bool) {
    let (status, body) = if accepted {
        (
            "200 OK",
            "请返回 Centaurus 查看授权结果。现在可以关闭此标签页。",
        )
    } else {
        ("400 Bad Request", "授权请求无效，请返回 Centaurus。")
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\n{body}",
        body.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(f: &Flow, q: &str) -> String {
        format!(
            "GET /auth/callback?state={}&{q} HTTP/1.1\r\nHost: {}\r\n\r\n",
            f.state, f.host
        )
    }

    #[test]
    fn original_registration_and_reauth() {
        let (_, f) = bind(None).unwrap();
        let url = f.authorize("urn:uuid:fixture", false).unwrap();
        assert!(
            url.starts_with(AUTHORIZE)
                && url.contains(DYNAMIC)
                && url.contains("agent_name_hint=Centaurus")
        );
        assert!(!url.contains(&f.verifier));
        let good = request(&f, "code=synthetic&client_id=one");
        assert_eq!(f.parse(good.as_bytes()).unwrap().client_id, "one");
        assert!(f
            .parse(good.replace(&f.host, "localhost").as_bytes())
            .is_err());
        assert!(f.parse(good.replace(&f.state, "bad").as_bytes()).is_err());
        assert_eq!(
            f.parse(request(&f, "error=access_denied").as_bytes()).err(),
            Some(CANCELLED)
        );
        for extra in [
            "Host: localhost",
            "X-Forwarded-For: 127.0.0.1",
            "Content-Length: 1",
        ] {
            let invalid = good.replace("\r\n\r\n", &format!("\r\n{extra}\r\n\r\n"));
            assert_eq!(f.parse(invalid.as_bytes()).err(), Some(CALLBACK));
        }
        for q in [
            "code=x",
            "code=x&client_id=dynamic_agent_client",
            "code=x&client_id=y&%63ode=z",
            "code=x&client_id=y&error=denied",
            "code=%00&client_id=y",
            "code=x&client_id=y&%73tate=dup",
            "code=x&client_id=y&iss=https%3A%2F%2Fexample.invalid",
        ] {
            assert!(f.parse(request(&f, q).as_bytes()).is_err())
        }
        let (_, again) = bind(Some(("alice", "one"))).unwrap();
        let url = again.authorize("urn:uuid:fixture", true).unwrap();
        assert!(url.contains("prompt=consent") && !url.contains("agent_name_hint"));
        assert!(again
            .parse(request(&again, "code=x&client_id=two").as_bytes())
            .is_err());
        assert_eq!(
            again
                .parse(request(&again, "code=x").as_bytes())
                .unwrap()
                .client_id,
            "one"
        );
    }

    #[test]
    fn exclusive_listener_consumed_and_response_redacted() {
        let (listener, f) = bind(None).unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(TcpListener::bind(addr).is_err());
        let mut peer = TcpStream::connect(addr).unwrap();
        peer.write_all(request(&f, "code=synthetic&client_id=one").as_bytes())
            .unwrap();
        let reply = f
            .receive(
                listener,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(reply.client_id, "one");
        let mut page = String::new();
        peer.read_to_string(&mut page).unwrap();
        assert!(
            page.contains("no-store") && !page.contains("synthetic") && !page.contains(&f.state)
        );
    }
}

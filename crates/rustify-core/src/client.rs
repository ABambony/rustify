use crate::auth::AuthSession;
use crate::error::SpotifyError;
use crate::http_gate::{self, Operation};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, RANGE, USER_AGENT};
use reqwest::Method;
use serde_json::Value;
use rustify_proto::USER_AGENT as SPOTIFY_UA;

pub const SPOTIFY_DESKTOP_VERSION: &str = rustify_proto::DESKTOP_VERSION;
pub const SPOTIFY_USER_AGENT: &str = SPOTIFY_UA;

static ACCEPT_LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Web API distinguishes a transient rate limit from a depleted app quota.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectThrottle { RetryAfter(u64), QuotaExceeded { retry_after: u64 } }

fn quota_exceeded(error: &SpotifyError) -> bool {
    let SpotifyError::Status{status:429,body}=error else {return false;};
    serde_json::from_str::<Value>(body).ok().is_some_and(|v|
        v["error"]["reason"]=="QUOTA_EXCEEDED" || v["reason"]=="QUOTA_EXCEEDED")
}

/// Sets the `Accept-Language` sent to Spotify, so its labels come back in the UI's language.
pub fn set_accept_language(value: Option<String>) {
    if let Ok(mut slot) = ACCEPT_LANGUAGE.lock() {
        *slot = value;
    }
}

fn accept_language() -> Option<String> {
    ACCEPT_LANGUAGE.lock().ok().and_then(|v| v.clone())
}

/// The primary language tag ("id" from "id-ID,id;q=0.9"), with its country where the language is
/// written in two ways.
pub fn language_code() -> Option<String> {
    let full = accept_language()?;
    let first = full.split([',', ';']).next()?;
    let code = first.split('-').next().unwrap_or(first);
    Some(if matches!(code, "pt" | "zh") { first } else { code }.to_string())
}

/// Thin authenticated HTTP client for Spotify spclient / api-partner.
///
/// Can be built either from a static token (`ApiClient::new`) or from a shared
/// auto-refreshing [`AuthSession`] (`ApiClient::from_session`). With a session,
/// requests refresh near expiry and transparently retry once on HTTP 401.
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    token: String,
    session: Option<AuthSession>,
    gate:Option<std::sync::Arc<http_gate::Gate>>,
}

impl ApiClient {
    pub fn new(token: &str) -> Self {
        Self {
            http: build_http(),
            token: token.to_string(),
            session: None,
            gate:http_gate::shared(),
        }
    }

    pub fn from_session(session: &AuthSession) -> Self {
        Self {
            http: build_http(),
            token: String::new(),
            session: Some(session.clone()),
            gate:http_gate::shared(),
        }
    }

    async fn bearer(&self) -> Result<String, SpotifyError> {
        if let Some(session) = &self.session {
            return session.token().await;
        }
        if self.token.is_empty() {
            return Err(SpotifyError::MissingToken);
        }
        Ok(self.token.clone())
    }

    async fn send_auth<F>(&self, url:&str, build:F) -> Result<reqwest::Response,SpotifyError>
    where F:Fn(&str)->reqwest::RequestBuilder {
        self.send_auth_with(Operation::for_url(url,false),true,false,None,build).await
    }

    async fn send_auth_with<F>(&self, op:Operation, retry_401:bool, probe:bool, cancel:Option<&std::sync::atomic::AtomicBool>, build:F)->Result<reqwest::Response,SpotifyError>
    where F:Fn(&str)->reqwest::RequestBuilder {
        let token=self.bearer().await?;
        let resp=self.send_guarded(build(&token),op,probe,cancel).await?;
        if retry_401 && resp.status().as_u16()==401 {
            if let Some(session)=&self.session {
                if let Ok(new_token)=session.refresh_after_unauthorized(&token).await {
                    if new_token!=token {return self.send_guarded(build(&new_token),op,false,cancel).await;}
                }
            }
        }
        Ok(resp)
    }

    fn validate_session(&self)->Result<(),SpotifyError>{
        if self.session.as_ref().is_some_and(AuthSession::is_invalidated){return Err(SpotifyError::MissingToken);}
        Ok(())
    }
    async fn send_guarded(&self,request:reqwest::RequestBuilder,op:Operation,probe:bool,cancel:Option<&std::sync::atomic::AtomicBool>)->Result<reqwest::Response,SpotifyError>{
        let check=||self.validate_session();
        match &self.gate{
            Some(g)=>g.send_checked(request,op,probe,cancel,Some(&check)).await,
            None=>http_gate::send_checked(request,op,probe,cancel,Some(&check)).await,
        }
    }
    /// Forces a fresh access token from the backing session. Used when a
    /// PlayPlay license call returns 403 for every format, which can happen
    /// when an access token was invalidated by another Spotify process.
    pub async fn force_refresh(&self) -> bool {
        match &self.session {
            Some(session) => session.refresh().await.is_ok(),
            None => false,
        }
    }

    pub async fn get_json(&self, url: &str) -> Result<Value, SpotifyError> {
        let resp = self
            .send_auth(url, |token| {
                let mut req = self.http
                    .get(url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header(ACCEPT, "application/json")
                    .header(USER_AGENT, SPOTIFY_UA)
                    .header("App-Platform", "Win32")
                    .header("Spotify-App-Version", SPOTIFY_DESKTOP_VERSION);
                if let Some(lang) = accept_language() {
                    req = req.header(reqwest::header::ACCEPT_LANGUAGE, lang);
                }
                req
            })
            .await?;
        decode_json(resp).await
    }

    pub async fn get_bytes(&self, url: &str, accept: &str) -> Result<Vec<u8>, SpotifyError> {
        self.get_with_headers(url, &[("Accept", accept)]).await
    }

    pub async fn get_with_headers(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, SpotifyError> {
        let resp = self
            .send_auth(url, |token| {
                let mut req = self.http
                    .get(url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header(USER_AGENT, SPOTIFY_UA)
                    .header("App-Platform", "Win32")
                    .header("Spotify-App-Version", SPOTIFY_DESKTOP_VERSION);
                for (key, value) in headers {
                    req = req.header(*key, *value);
                }
                req
            })
            .await?;
        decode_bytes(resp).await
    }

    pub async fn post_json(&self, url: &str, body: &Value) -> Result<Value, SpotifyError> {
        let resp = self
            .send_auth(url, |token| {
                let mut req = self.http
                    .request(Method::POST, url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header(ACCEPT, "application/json")
                    .header(CONTENT_TYPE, "application/json")
                    .header(USER_AGENT, SPOTIFY_UA)
                    .header("App-Platform", "Win32")
                    .header("Spotify-App-Version", SPOTIFY_DESKTOP_VERSION);
                if let Some(lang) = accept_language() {
                    req = req.header(reqwest::header::ACCEPT_LANGUAGE, lang);
                }
                req.json(body)
            })
            .await?;
        decode_json(resp).await
    }

    /// Authenticated PUT for player endpoints that return an empty 204 response.
    pub async fn put_json_no_content(&self, url: &str, body: &Value) -> Result<(), SpotifyError> {
        let resp = self
            .send_auth(url, |token| {
                self.http
                    .request(Method::PUT, url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .header(USER_AGENT, SPOTIFY_UA)
                    .json(body)
            })
            .await?;
        decode_bytes(resp).await?;
        Ok(())
    }

    /// One explicit Spotify Connect command. Returns the server cooldown for
    /// 429 without replaying a mutating request or discarding Retry-After.
    pub async fn connect_player_mutation(
        &self, post: bool, url: &str, body: &Value,
    ) -> Result<(), (SpotifyError, Option<ConnectThrottle>)> {
        self.connect_player_mutation_checked(post,url,body,None).await
    }
    pub async fn connect_player_mutation_checked(&self,post:bool,url:&str,body:&Value,validate:Option<&(dyn Fn()->Result<(),SpotifyError>+Sync)>)
        ->Result<(),(SpotifyError,Option<ConnectThrottle>)>{
        let token=self.bearer().await.map_err(|error|{let throttle=http_gate::throttle_from_error(&error);(error,throttle)})?;
        let request=self.http.request(if post{Method::POST}else{Method::PUT},url)
            .header(AUTHORIZATION,format!("Bearer {token}")).header(USER_AGENT,SPOTIFY_UA);
        let request=if post{request}else{request.json(body)};
        let check=||{self.validate_session()?;if let Some(validate)=validate{validate()?;}Ok(())};
        let resp=match &self.gate{
            Some(g)=>g.send_checked(request,Operation::PlayerWrite,false,None,Some(&check)).await,
            None=>http_gate::send_checked(request,Operation::PlayerWrite,false,None,Some(&check)).await,
        }.map_err(|error|{let throttle=http_gate::throttle_from_error(&error);(error,throttle)})?;
        let retry_after = (resp.status().as_u16() == 429)
            .then(|| retry_after_seconds(resp.headers()));
        decode_bytes(resp).await.map(|_| ()).map_err(|error| {
            let throttle=retry_after.map(|seconds|if quota_exceeded(&error){
                ConnectThrottle::QuotaExceeded { retry_after: seconds }
            }else{ConnectThrottle::RetryAfter(seconds)});
            (error,throttle)
        })
    }

    /// Spotify's public player GET endpoints can return 204 (no current
    /// playback). Preserve server throttles just like the mutation path.
    pub async fn connect_player_query(&self,url:&str)->Result<Option<Value>,(SpotifyError,Option<ConnectThrottle>)>{
        self.connect_player_query_with_probe(url,false).await
    }
    pub async fn connect_player_query_with_probe(&self,url:&str,explicit_probe:bool)->Result<Option<Value>,(SpotifyError,Option<ConnectThrottle>)>{
        self.connect_player_query_controlled(url,explicit_probe,None).await
    }
    pub async fn connect_player_query_controlled(&self,url:&str,explicit_probe:bool,cancel:Option<&std::sync::atomic::AtomicBool>)->Result<Option<Value>,(SpotifyError,Option<ConnectThrottle>)>{
        let op=Operation::for_url(url,false);
        let resp=self.send_auth_with(op,!explicit_probe,explicit_probe,cancel,|token|self.http.get(url)
            .header(AUTHORIZATION,format!("Bearer {token}"))
            .header(ACCEPT,"application/json")
            .header(USER_AGENT,SPOTIFY_UA)).await.map_err(|e|{let t=http_gate::throttle_from_error(&e);(e,t)})?;
        if resp.status().as_u16()==204 {return Ok(None);}
        let retry=(resp.status().as_u16()==429).then(||retry_after_seconds(resp.headers()));
        let bytes=decode_bytes(resp).await.map_err(|e|{
            let throttle=retry.map(|seconds|if quota_exceeded(&e){
                ConnectThrottle::QuotaExceeded { retry_after:seconds }
            }else{ConnectThrottle::RetryAfter(seconds)});
            (e,throttle)
        })?;
        serde_json::from_slice(&bytes).map(Some).map_err(|e|(SpotifyError::Json(e),None))
    }

    /// Any other method, with or without a body.
    pub async fn send_json(&self, method: Method, url: &str, body: Option<&Value>) -> Result<Vec<u8>, SpotifyError> {
        let resp = self
            .send_auth(url, |token| {
                let req = self.http
                    .request(method.clone(), url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header(USER_AGENT, SPOTIFY_UA)
                    .header("App-Platform", "Win32")
                    .header("Spotify-App-Version", SPOTIFY_DESKTOP_VERSION);
                match body {
                    Some(body) => req.json(body),
                    None => req,
                }
            })
            .await?;
        decode_bytes(resp).await
    }

    /// Authenticated POST with raw bytes and caller-provided headers. A
    /// `User-Agent` in `headers` overrides the default desktop UA.
    pub async fn post_bytes_with_headers(
        &self,
        url: &str,
        body: Vec<u8>,
        headers: &[(&str, &str)],
    ) -> Result<Vec<u8>, SpotifyError> {
        let has_ua = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
        let body = std::sync::Arc::new(body);
        let resp = self
            .send_auth(url, |token| {
                let mut req = self
                    .http
                    .request(Method::POST, url)
                    .header(AUTHORIZATION, format!("Bearer {token}"));
                for (k, v) in headers {
                    req = req.header(*k, *v);
                }
                if !has_ua {
                    req = req.header(USER_AGENT, SPOTIFY_UA);
                }
                req.body((*body).clone())
            })
            .await?;
        decode_bytes(resp).await
    }

    /// Unauthenticated GET with caller-provided headers (e.g. CDN audio).
    pub async fn get_public_bytes(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<Vec<u8>, SpotifyError> {
        self.validate_session()?;
        let has_ua = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
        let mut req = self.http.request(Method::GET, url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        if !has_ua {
            req = req.header(USER_AGENT, SPOTIFY_UA);
        }
        let resp = req.send().await?;
        decode_bytes(resp).await
    }

    /// Unauthenticated GET that hands over the body as it arrives. `offset`
    /// asks for the rest of a file after an interrupted download.
    pub async fn open_public(
        &self,
        url: &str,
        offset: u64,
    ) -> Result<reqwest::Response, SpotifyError> {
        self.validate_session()?;
        let resp = self
            .http
            .request(Method::GET, url)
            .header(RANGE, format!("bytes={offset}-"))
            .send()
            .await?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(SpotifyError::Status { status, body });
        }
        if offset > 0 && status != 206 {
            return Err(SpotifyError::Status {
                status,
                body: "server ignored the range request".into(),
            });
        }
        Ok(resp)
    }
}

fn build_http() -> reqwest::Client {
    crate::proxy::client_builder()
        .user_agent(SPOTIFY_UA)
        .build()
        .expect("build reqwest client")
}

/// Spotify sends Retry-After in seconds. Accept HTTP-date as well and use a
/// conservative fallback if a rate-limited response omitted its deadline.
pub fn retry_after_seconds(headers: &reqwest::header::HeaderMap) -> u64 {
    explicit_retry_after_seconds(headers).unwrap_or(120)
}
/// A quota reset cannot be guessed from a missing or malformed header.
pub fn explicit_retry_after_seconds(headers:&reqwest::header::HeaderMap)->Option<u64>{
    use std::time::{SystemTime,UNIX_EPOCH};
    let value=headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    if let Ok(seconds)=value.trim().parse::<u64>(){return Some(seconds.max(1));}
    let deadline=http_date_seconds(value)?;
    let now=headers.get(reqwest::header::DATE).and_then(|v|v.to_str().ok()).and_then(http_date_seconds)
        .unwrap_or_else(||SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs());
    Some(deadline.saturating_sub(now).max(1))
}

fn http_date_seconds(value: &str) -> Option<u64> {
    // IMF-fixdate (the required HTTP sender format), e.g. Wed, 21 Oct 2015 07:28:00 GMT.
    let mut fields = value.split_ascii_whitespace();
    fields.next()?;
    let day: i64 = fields.next()?.parse().ok()?;
    let month_name = fields.next()?;
    let month = ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"]
        .iter().position(|m| *m == month_name)? as i64 + 1;
    let year: i64 = fields.next()?.parse().ok()?;
    let mut clock = fields.next()?.split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next()?.parse().ok()?;
    if fields.next()? != "GMT" || fields.next().is_some() || clock.next().is_some() ||
        !(1970..=9999).contains(&year) || !(1..=31).contains(&day) ||
        !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) { return None; }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    u64::try_from(days * 86400 + hour * 3600 + minute * 60 + second).ok()
}

async fn decode_json(resp: reqwest::Response) -> Result<Value, SpotifyError> {
    let bytes = decode_bytes(resp).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn decode_bytes(resp: reqwest::Response) -> Result<Vec<u8>, SpotifyError> {
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await?;
    if !(200..300).contains(&status) {
        let body = String::from_utf8_lossy(&bytes).to_string();
        return Err(SpotifyError::Status { status, body });
    }
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[tokio::test]
    async fn shared_transport_stops_concurrent_catalog_and_connect_after_first_429(){
        use std::sync::Arc;
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/",listener.local_addr().unwrap());
        let server=std::thread::spawn(move||{
            let (mut stream,_)=listener.accept().unwrap();
            let _=stream.read(&mut[0;4096]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 97\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(150));
            assert!(listener.accept().is_err(),"more than one wire request");
        });
        let gate=Arc::new(http_gate::Gate::new(None));
        let mut a=ApiClient::new("fixture");a.gate=Some(gate.clone());
        let mut b=ApiClient::new("fixture");b.gate=Some(gate.clone());
        let empty=serde_json::json!({});
        let (catalog,command,read,optional)=tokio::join!(
            a.get_json(&url),b.connect_player_mutation(false,&url,&empty),a.connect_player_query(&url),
            async{gate.send(reqwest::Client::new().get(&url),Operation::OptionalReport,false).await});
        assert!(matches!(catalog,Err(SpotifyError::Status{status:429,..})));
        assert!(matches!(command.unwrap_err().1,Some(ConnectThrottle::RetryAfter(_))));
        assert!(matches!(read.unwrap_err().1,Some(ConnectThrottle::RetryAfter(_))));
        assert!(optional.is_err());
        server.join().unwrap();
    }

    #[test]
    fn connect_retry_after_seconds_and_http_date() {
        let mut headers = reqwest::header::HeaderMap::new();
        assert_eq!(retry_after_seconds(&headers), 120);
        headers.insert(reqwest::header::RETRY_AFTER, "180".parse().unwrap());
        assert_eq!(retry_after_seconds(&headers), 180);
        headers.insert(reqwest::header::DATE, "Wed, 21 Oct 2015 07:28:00 GMT".parse().unwrap());
        headers.insert(reqwest::header::RETRY_AFTER, "Wed, 21 Oct 2015 07:30:05 GMT".parse().unwrap());
        assert_eq!(retry_after_seconds(&headers), 125);
    }

    #[tokio::test]
    async fn connect_mutation_preserves_429_retry_after() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0u8; 4096]).unwrap();
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 97\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let error = ApiClient::new("test-only").connect_player_mutation(false, &url, &serde_json::json!({}))
            .await.unwrap_err();
        assert!(matches!(error.0, SpotifyError::Status { status: 429, .. }));
        assert_eq!(error.1, Some(ConnectThrottle::RetryAfter(97)));
        server.join().unwrap();
    }

    #[tokio::test]
    async fn connect_public_query_handles_204_without_json_and_honors_429(){
        for (response,empty) in [
            ("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",true),
            ("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 45\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",false)
        ]{
            let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url=format!("http://{}/",listener.local_addr().unwrap());
            let server=std::thread::spawn(move||{
                let (mut stream,_)=listener.accept().unwrap();
                let _=stream.read(&mut [0u8;4096]).unwrap();
                stream.write_all(response.as_bytes()).unwrap();
            });
            let result=ApiClient::new("test-only").connect_player_query(&url).await;
            if empty{assert!(result.unwrap().is_none());}
            else{assert_eq!(result.unwrap_err().1,Some(ConnectThrottle::RetryAfter(45)));}
            server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn connect_distinguishes_depleted_quota_from_retry_after() {
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/",listener.local_addr().unwrap());
        let server=std::thread::spawn(move|| {
            let (mut stream,_)=listener.accept().unwrap();
            let _=stream.read(&mut [0u8;4096]).unwrap();
            let body=r#"{"error":{"status":429,"reason":"QUOTA_EXCEEDED"}}"#;
            write!(stream,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 10\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let e=ApiClient::new("test-only").connect_player_mutation(false,&url,&serde_json::json!({})).await.unwrap_err();
        assert_eq!(e.1,Some(ConnectThrottle::QuotaExceeded { retry_after:10 }));
        server.join().unwrap();
    }

    #[tokio::test]
    async fn spotify_is_asked_for_the_language_of_the_app() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = s.read(&mut buf).unwrap();
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}").unwrap();
            String::from_utf8_lossy(&buf[..n]).to_lowercase()
        });
        set_accept_language(Some("fr-FR,fr;q=0.9".into()));
        ApiClient::new("t").get_json(&url).await.unwrap();
        set_accept_language(None);
        assert!(server.join().unwrap().contains("accept-language: fr-fr,fr;q=0.9\r\n"));
    }
}

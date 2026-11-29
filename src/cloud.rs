//! The accounts service, as this agent speaks to it: linking with a code, then its own key.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use voxelport_core::secrets;

const KEY_FILE: &str = "agent-key";

#[derive(Debug)]
pub enum CloudError {
    /// The key is no longer accepted: the agent was removed on the website.
    Unlinked,
    Other(String),
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CloudError::Unlinked => f.write_str("This agent is not linked."),
            CloudError::Other(e) => f.write_str(e),
        }
    }
}

/// A development build may point somewhere else for testing; a release build cannot.
fn base() -> String {
    let over = if cfg!(debug_assertions) { std::env::var("VOXELPORT_ACCOUNTS_URL").ok().filter(|v| !v.is_empty()) } else { None };
    over.unwrap_or_else(|| "https://accounts.voxelport.in".into())
}

fn call(method: &str, path: &str, key: Option<&str>, body: Option<&Value>) -> Result<Value, CloudError> {
    // The sync call is held open by the server for up to 25 seconds.
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(40)).user_agent(concat!("voxelport-agent/", env!("CARGO_PKG_VERSION"))).build();
    let mut request = agent.request(method, &format!("{}{path}", base()));
    if let Some(key) = key {
        request = request.set("authorization", &format!("Bearer {key}"));
    }
    let answer = match body {
        Some(body) => request.set("content-type", "application/json").send_string(&body.to_string()),
        None => request.call(),
    };
    match answer {
        Ok(response) => {
            let text = response.into_string().map_err(|e| CloudError::Other(e.to_string()))?;
            serde_json::from_str(&text).map_err(|_| CloudError::Other("The service did not answer as expected.".into()))
        }
        Err(ureq::Error::Status(401, _)) => Err(CloudError::Unlinked),
        Err(ureq::Error::Status(status, response)) => {
            let said = response.into_string().ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["error"].as_str().map(String::from));
            Err(CloudError::Other(said.unwrap_or_else(|| format!("The service answered {status}."))))
        }
        Err(e) => Err(CloudError::Other(e.to_string())),
    }
}

#[derive(Clone)]
pub struct Cloud {
    key: String,
}

impl Cloud {
    pub fn sync(&self, revision: &str) -> Result<Value, CloudError> {
        call("GET", &format!("/api/agent/sync?revision={revision}&version={}", env!("CARGO_PKG_VERSION")), Some(&self.key), None)
    }

    pub fn report(&self, body: &Value) -> Result<(), CloudError> {
        call("POST", "/api/agent/report", Some(&self.key), Some(body)).map(|_| ())
    }

    pub fn load(data: &Path) -> Option<Cloud> {
        let saved = std::fs::read(key_file(data)).ok()?;
        let secrets = secrets::platform_secrets();
        let key = match saved.strip_prefix(b"enc:") {
            Some(cipher) => secrets.decrypt(cipher)?,
            None => String::from_utf8(saved).ok()?.trim().to_string(),
        };
        (!key.is_empty()).then_some(Cloud { key })
    }

    pub fn forget(data: &Path) -> std::io::Result<()> {
        match std::fs::remove_file(key_file(data)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Shows the code and waits for it to be approved on the website.
    pub fn link(data: &Path, show: impl Fn(&str, &str)) -> Result<Cloud, String> {
        let platform = if cfg!(windows) { "windows" } else if cfg!(target_os = "linux") { "linux" } else { std::env::consts::OS };
        let start = call("POST", "/api/agent/claim/start", None, Some(&json!({ "platform": platform, "version": env!("CARGO_PKG_VERSION") }))).map_err(|e| e.to_string())?;
        let (code, secret, url) = (start["code"].as_str().unwrap_or_default(), start["secret"].as_str().unwrap_or_default(), start["url"].as_str().unwrap_or_default());
        if code.is_empty() || secret.is_empty() {
            return Err("The service did not give a linking code.".into());
        }
        show(code, url);
        let minutes = start["expiresIn"].as_u64().unwrap_or(600).min(900);
        let until = std::time::Instant::now() + Duration::from_secs(minutes);
        while std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_secs(2));
            let answer = match call("POST", "/api/agent/claim/poll", None, Some(&json!({ "secret": secret }))) {
                Ok(answer) => answer,
                Err(_) => continue,
            };
            match answer["status"].as_str() {
                Some("approved") => {
                    let key = answer["key"].as_str().filter(|k| !k.is_empty()).ok_or("The service did not give a key.")?.to_string();
                    save_key(data, &key)?;
                    return Ok(Cloud { key });
                }
                Some("denied") => return Err("The request was refused on the website.".into()),
                Some("expired") => break,
                _ => {}
            }
        }
        Err("The code expired. Run the agent again.".into())
    }
}

fn key_file(data: &Path) -> PathBuf {
    data.join(KEY_FILE)
}

fn save_key(data: &Path, key: &str) -> Result<(), String> {
    let secrets = secrets::platform_secrets();
    // Encrypted for this user where the system can; otherwise readable by this user only.
    let bytes = match secrets.available().then(|| secrets.encrypt(key)).flatten() {
        Some(cipher) => [b"enc:".as_slice(), &cipher].concat(),
        None => key.as_bytes().to_vec(),
    };
    let file = key_file(data);
    std::fs::write(&file, bytes).map_err(|e| format!("Cannot save the key: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

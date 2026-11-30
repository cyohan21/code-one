use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use url::Url;

pub(super) const IDS: [&str; 5] = ["ollama", "anthropic", "google", "xai", "openai-api"];

fn db() -> Result<Connection, String> {
    let root = code_one_protocol::profile().map_err(|_| "Could not locate Code One settings.")?;
    let db = Connection::open(root.join("provider-settings.sqlite3"))
        .map_err(|_| "Could not open provider settings.")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS preference(name TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .map_err(|_| "Could not initialize provider settings.")?;
    Ok(db)
}
fn setting(name: &str) -> Result<Option<String>, String> {
    db()?
        .query_row("SELECT value FROM preference WHERE name=?1", [name], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|_| "Could not read provider settings.".into())
}
fn write_setting(name: &str, value: &str) -> Result<(), String> {
    db()?.execute("INSERT INTO preference(name,value) VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET value=excluded.value",params![name,value]).map(|_|()).map_err(|_|"Could not save provider settings.".into())
}

fn normalize_host(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let value = if raw.contains("://") {
        raw.into()
    } else {
        format!("http://{raw}")
    };
    let url = Url::parse(&value).map_err(|_| "Enter an HTTP or HTTPS Ollama server address.")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("Enter a server origin, for example http://localhost:11434.".into());
    }
    Ok(url.origin().ascii_serialization())
}
pub fn set_host(raw: &str) -> Result<(), String> {
    write_setting("ollama.host", &normalize_host(raw)?)
}

pub(super) fn host(id: &str) -> Result<String, String> {
    match id {
        "ollama" => normalize_host(
            &setting("ollama.host")?
                .or_else(|| std::env::var("OLLAMA_HOST").ok())
                .unwrap_or_else(|| "http://127.0.0.1:11434".into()),
        ),
        "anthropic" => Ok("https://api.anthropic.com".into()),
        "google" => Ok("https://generativelanguage.googleapis.com".into()),
        "xai" => Ok("https://api.x.ai".into()),
        "openai-api" => Ok("https://api.openai.com".into()),
        _ => Err("Unknown provider.".into()),
    }
}
fn env_names(id: &str, host: &str) -> &'static [&'static str] {
    match id {
        "anthropic" => &["ANTHROPIC_API_KEY"],
        "google" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "xai" => &["XAI_API_KEY"],
        "openai-api" => &["OPENAI_API_KEY"],
        "ollama" if host == "https://ollama.com" => &["OLLAMA_API_KEY"],
        _ => &[],
    }
}
fn slot(id: &str, host: &str) -> String {
    format!("{id}@{host}")
}
#[cfg(target_os = "macos")]
fn service() -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let root = code_one_protocol::profile()
        .and_then(|p| p.canonicalize())
        .map_err(|_| "Cannot locate the Code One profile.")?;
    Ok(format!(
        "com.openly.code-one.providers.{:x}",
        Sha256::digest(root.as_os_str().as_encoded_bytes())
    ))
}
fn env_key(id: &str, host: &str) -> Option<String> {
    env_names(id, host)
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
}
pub(super) fn key(id: &str, host: &str) -> Result<Option<String>, String> {
    let slot = slot(id, host);
    if setting(&slot)?.as_deref() == Some("keychain") {
        #[cfg(target_os = "macos")]
        {
            let bytes = security_framework::passwords::get_generic_password(&service()?, &slot)
                .map_err(|_| "Could not read the saved provider key from Keychain.")?;
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "The saved provider key is invalid.".into());
        }
    }
    let key = env_key(id, host);
    if key.is_none() && id != "ollama" {
        return Err("Connect a provider API key in Settings first.".into());
    }
    Ok(key)
}
pub fn save_key(id: &str, expected: &str, key: &str) -> Result<(), String> {
    let current = host(id)?;
    if current != expected {
        return Err("The provider host changed. Refresh before saving a key.".into());
    }
    if !current.starts_with("https://") {
        return Err("Use HTTPS to protect an Ollama API key.".into());
    }
    if key.trim().is_empty() || key.len() > 8192 || key.chars().any(char::is_control) {
        return Err("Enter a valid API key.".into());
    }
    #[cfg(target_os = "macos")]
    {
        let slot = slot(id, &current);
        security_framework::passwords::set_generic_password(
            &service()?,
            &slot,
            key.trim().as_bytes(),
        )
        .map_err(|_| "Keychain could not save the provider key.")?;
        write_setting(&slot, "keychain")
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Use the provider's environment variable on this platform.".into())
    }
}
pub fn forget_key(id: &str, expected: &str) -> Result<(), String> {
    let current = host(id)?;
    if current != expected {
        return Err("The provider host changed. Refresh before removing a key.".into());
    }
    let slot = slot(id, &current);
    #[cfg(target_os = "macos")]
    if setting(&slot)?.as_deref() == Some("keychain") {
        if let Err(e) = security_framework::passwords::delete_generic_password(&service()?, &slot)
            && e.code() != -25300
        {
            return Err("Could not remove the saved provider key.".into());
        }
    }
    write_setting(&slot, "")
}
pub fn statuses() -> Result<Vec<Value>, String> {
    IDS.into_iter().map(|id|{
        let host=host(id)?;let slot=slot(id,&host);
        let source=if setting(&slot)?.as_deref()==Some("keychain"){"Keychain"}else if env_key(id,&host).is_some(){"Environment"}else if id=="ollama"{"No key"}else{"Missing key"};
        Ok(json!({"id":id,"host":host,"auth":source,"canStore":cfg!(target_os="macos") && host.starts_with("https://"),"environment":env_names(id,&host).first()}))
    }).collect()
}

pub fn choice() -> Result<Value, String> {
    setting("chat.choice")?
        .map(|v| serde_json::from_str(&v).map_err(|_| "Could not read the selected model.".into()))
        .transpose()
        .map(|v| v.unwrap_or(Value::Null))
}
pub fn set_choice(id: &str, model: &str, origin: &str) -> Result<(), String> {
    write_setting(
        "chat.choice",
        &json!({"provider":id,"model":model,"host":origin}).to_string(),
    )
}

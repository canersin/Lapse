use std::collections::BTreeMap;
use std::path::Path;

pub const CATBOX_URL: &str = "https://catbox.moe/user/api.php";
pub const CATBOX_MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Sxcu {
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "RequestMethod", default = "post")]
    pub request_method: String,
    #[serde(rename = "RequestURL")]
    pub request_url: String,
    #[serde(rename = "Headers", default)]
    pub headers: BTreeMap<String, String>,
    #[serde(rename = "Body", default = "multipart_form_data")]
    pub body: String,
    #[serde(rename = "Arguments", default)]
    pub arguments: BTreeMap<String, String>,
    #[serde(rename = "FileFormName", default = "file")]
    pub file_form_name: String,
    #[serde(rename = "URL", default)]
    pub url: String,
}

fn post() -> String {
    "POST".to_string()
}

fn multipart_form_data() -> String {
    "MultipartFormData".to_string()
}

fn file() -> String {
    "file".to_string()
}

pub fn parse_sxcu(text: &str) -> Result<Sxcu, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let sxcu: Sxcu = serde_json::from_str(text)
        .map_err(|e| format!("invalid .sxcu file: {}", e))?;
    if sxcu.request_method.to_uppercase() != "POST" || sxcu.body != "MultipartFormData" {
        return Err("only POST multipart uploaders are supported".to_string());
    }
    Ok(sxcu)
}

fn json_value_at<'a>(v: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut cur = v;
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] != b'.' && bytes[i] != b'[' {
            i += 1;
        }
        let key = &path[start..i];
        if !key.is_empty() {
            cur = cur.get(key)?;
        }
        if i < bytes.len() && bytes[i] == b'[' {
            i += 1;
            let idx_start = i;
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            let idx_str = &path[idx_start..i];
            let idx: usize = idx_str.parse().ok()?;
            cur = cur.get(idx)?;
            if i < bytes.len() {
                i += 1; // skip ']'
            }
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
        }
    }
    Some(cur)
}

fn json_value_to_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub fn link_from_response(template: &str, body: &str) -> Result<String, String> {
    let trimmed = body.trim();
    if template.is_empty() || template == "{response}" || template == "$response$" {
        let result = trimmed.to_string();
        if result.starts_with("http://") || result.starts_with("https://") {
            Ok(result)
        } else {
            let preview: String = body.chars().take(200).collect();
            Err(format!("the uploader answered: {}", preview))
        }
    } else {
        // Only templates that read JSON need the answer to be JSON.
        let parsed: serde_json::Value = if template.contains("json:") {
            serde_json::from_str(trimmed).map_err(|_| {
                let preview: String = body.chars().take(200).collect();
                format!("the uploader answered: {}", preview)
            })?
        } else {
            serde_json::Value::Null
        };

        let mut result = template.to_string();

        // Replace {json:PATH} patterns
        loop {
            if let Some(start) = result.find("{json:") {
                if let Some(end) = result[start..].find('}') {
                    let abs_end = start + end;
                    let path = &result[start + 6..abs_end];
                    match json_value_at(&parsed, path)
                        .and_then(json_value_to_string)
                    {
                        Some(val) => {
                            result = format!("{}{}{}", &result[..start], val, &result[abs_end + 1..]);
                        }
                        None => {
                            return Err(format!("the uploader's answer has no {}", path));
                        }
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        // Replace $json:PATH$ patterns
        loop {
            if let Some(start) = result.find("$json:") {
                if let Some(rel_end) = result[start + 6..].find('$') {
                    let abs_end = start + 6 + rel_end;
                    let path = &result[start + 6..abs_end];
                    match json_value_at(&parsed, path)
                        .and_then(json_value_to_string)
                    {
                        Some(val) => {
                            result = format!("{}{}{}", &result[..start], val, &result[abs_end + 1..]);
                        }
                        None => {
                            return Err(format!("the uploader's answer has no {}", path));
                        }
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        // Replace remaining {response} / $response$
        if template.contains("{response}") || template.contains("$response$") {
            result = result.replace("{response}", trimmed).replace("$response$", trimmed);
        }

        if result.starts_with("http://") || result.starts_with("https://") {
            Ok(result)
        } else {
            let preview: String = body.chars().take(200).collect();
            Err(format!("the uploader answered: {}", preview))
        }
    }
}

/// The uploader file named in the settings, with a leading `~` meaning the home folder.
pub fn uploader_path(setting: &str) -> std::path::PathBuf {
    let s = setting.trim();
    match (s.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => std::path::Path::new(&home).join(rest),
        _ => std::path::PathBuf::from(s),
    }
}

/// Uploads `path` with the uploader picked in the settings (catbox.moe unless a ShareX
/// uploader is set) and returns the link.
pub fn upload_with_settings(path: &Path) -> Result<String, String> {
    let uploader = crate::config::Config::load().map(|c| c.uploader).unwrap_or_default();
    if uploader.trim().is_empty() {
        upload_catbox(path, None)
    } else {
        std::fs::read_to_string(uploader_path(&uploader))
            .map_err(|e| format!("can't read the uploader file: {e}"))
            .and_then(|text| parse_sxcu(&text))
            .and_then(|sxcu| upload_sxcu(&sxcu, path))
    }
}

/// Uploads `path` in the background with the uploader picked in the settings (catbox.moe
/// unless a ShareX uploader is set), copies the link and says so in a notification.
pub fn upload_and_copy_link(path: std::path::PathBuf) {
    std::thread::spawn(move || {
        match upload_with_settings(&path) {
            Ok(link) => {
                crate::streamable::copy_to_clipboard(&link);
                crate::utils::send_notification("Lapse", &format!("Link copied: {link}"), "emblem-shared");
            }
            Err(e) => crate::utils::send_notification("Lapse - Upload failed", &e, "dialog-error"),
        }
    });
}

pub fn upload_catbox(path: &Path, userhash: Option<&str>) -> Result<String, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| e.to_string())?;
    if meta.len() > CATBOX_MAX_BYTES {
        return Err("catbox takes files up to 200 MB".to_string());
    }

    let mut fields: Vec<(String, String)> = vec![
        ("reqtype".to_string(), "fileupload".to_string()),
    ];
    if let Some(h) = userhash {
        if !h.is_empty() {
            fields.push(("userhash".to_string(), h.to_string()));
        }
    }

    let body = crate::http::post_multipart(
        CATBOX_URL,
        &[],
        &fields,
        "fileToUpload",
        path,
        900,
    )
    .map_err(|e| e.to_string())?;

    link_from_response("", &body)
}

pub fn upload_sxcu(sxcu: &Sxcu, path: &Path) -> Result<String, String> {
    let headers: Vec<(String, String)> = sxcu
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let fields: Vec<(String, String)> = sxcu
        .arguments
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let body = crate::http::post_multipart(
        &sxcu.request_url,
        &headers,
        &fields,
        &sxcu.file_form_name,
        path,
        300,
    )
    .map_err(|e| e.to_string())?;

    link_from_response(&sxcu.url, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sxcu_typical() {
        let text = "\u{feff}{\n  \"Version\": \"1.0\",\n  \"Name\": \"Test Uploader\",\n  \"DestinationType\": \"ImageUploader\",\n  \"RequestMethod\": \"POST\",\n  \"RequestURL\": \"https://example.com/upload\",\n  \"Headers\": {\"X-Key\": \"abc123\"},\n  \"Body\": \"MultipartFormData\",\n  \"Arguments\": {\"type\": \"image\"},\n  \"FileFormName\": \"file\",\n  \"URL\": \"{json:files[0].url}\",\n  \"ErrorMessage\": \"Upload failed\"\n}";
        let sxcu = parse_sxcu(text).unwrap();
        assert_eq!(sxcu.name, "Test Uploader");
        assert_eq!(sxcu.request_method, "POST");
        assert_eq!(sxcu.request_url, "https://example.com/upload");
        assert_eq!(sxcu.headers.get("X-Key").unwrap(), "abc123");
        assert_eq!(sxcu.body, "MultipartFormData");
        assert_eq!(sxcu.arguments.get("type").unwrap(), "image");
        assert_eq!(sxcu.file_form_name, "file");
        assert_eq!(sxcu.url, "{json:files[0].url}");
    }

    #[test]
    fn test_parse_sxcu_rejects_get() {
        let text = r#"{"RequestURL":"https://x.com","RequestMethod":"GET","Body":"MultipartFormData"}"#;
        let err = parse_sxcu(text).unwrap_err();
        assert_eq!(err, "only POST multipart uploaders are supported");
    }

    #[test]
    fn test_link_from_response_json_dollar() {
        let body = r#"{"files":[{"url":"https://img.example.com/abc.png"}]}"#;
        let result = link_from_response("$json:files[0].url$", body).unwrap();
        assert_eq!(result, "https://img.example.com/abc.png");
    }

    #[test]
    fn test_link_from_response_json_brace() {
        let body = r#"{"data":{"link":"https://example.com/file.zip"}}"#;
        let result = link_from_response("{json:data.link}", body).unwrap();
        assert_eq!(result, "https://example.com/file.zip");
    }

    #[test]
    fn test_link_from_response_plain_text() {
        let body = "https://catbox.moe/abc.txt\n";
        let result = link_from_response("", body).unwrap();
        assert_eq!(result, "https://catbox.moe/abc.txt");
    }

    #[test]
    fn test_link_from_response_missing_path() {
        let body = r#"{"files":[]}"#;
        let err = link_from_response("{json:files[0].url}", body).unwrap_err();
        assert_eq!(err, "the uploader's answer has no files[0].url");
    }

    #[test]
    fn test_link_from_response_non_url() {
        let body = "not a url at all";
        let err = link_from_response("", body).unwrap_err();
        assert!(err.starts_with("the uploader answered: "));
    }

    #[test]
    fn plain_answers_fill_a_response_template() {
        assert_eq!(link_from_response("https://i.example.com/{response}", "abc.mp4\n").unwrap(), "https://i.example.com/abc.mp4");
    }
}

use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

// GitHub OAuth App「Xgit」的 Client ID（公开标识符，设备码流程不需要 client_secret）。
// 应用侧已开启令牌过期 + 刷新，登录实现含 refresh_token 静默刷新（见 refresh_access_token）。
const CLIENT_ID: &str = "Ov23li8z1A1OylUbgkZy";
const SCOPE: &str = "read:user public_repo";

const STORE_FILE: &str = "auth.json";
const TOKEN_KEY: &str = "github_token";

// 令牌持久化：阶段 1 先用 tauri-plugin-store 落盘。
// TODO(发布前): 安卓正式版改走 Keystore 包裹加密存储（计划要求），此处只换存储层，命令接口不变。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredToken {
    access_token: String,
    refresh_token: Option<String>,
    /// access_token 到期时刻（Unix 秒）；None 表示不过期（旧式令牌）。
    expires_at: Option<i64>,
    /// 登录时的 GitHub 用户名，离线放行时用于显示。
    #[serde(default)]
    login: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub login: String,
    pub avatar_url: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
    error_description: Option<String>,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Xgit/0.1.0")
        .build()
        .map_err(|e| e.to_string())
}

fn load_token(app: &AppHandle) -> Option<StoredToken> {
    let store = app.store(STORE_FILE).ok()?;
    let value = store.get(TOKEN_KEY)?;
    serde_json::from_value(value).ok()
}

fn save_token(app: &AppHandle, token: &StoredToken) -> Result<(), String> {
    let store = app.store(STORE_FILE).map_err(|e| e.to_string())?;
    let value = serde_json::to_value(token).map_err(|e| e.to_string())?;
    store.set(TOKEN_KEY, value);
    store.save().map_err(|e| e.to_string())
}

fn clear_token(app: &AppHandle) {
    if let Ok(store) = app.store(STORE_FILE) {
        store.delete(TOKEN_KEY);
        let _ = store.save();
    }
}

async fn fetch_user(access_token: &str) -> Result<UserInfo, String> {
    let client = http_client()?;
    let resp = client
        .get("https://api.github.com/user")
        .bearer_auth(access_token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("请求 GitHub 失败：{e}"))?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("unauthorized".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    resp.json::<UserInfo>()
        .await
        .map_err(|e| format!("解析用户信息失败：{e}"))
}

async fn refresh_access_token(app: &AppHandle, token: &StoredToken) -> Result<StoredToken, String> {
    let refresh = token
        .refresh_token
        .clone()
        .ok_or_else(|| "没有刷新令牌".to_string())?;
    let client = http_client()?;
    let resp = client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("刷新令牌失败：{e}"))?;
    let body: TokenResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析刷新结果失败：{e}"))?;
    let access = body
        .access_token
        .ok_or_else(|| body.error_description.or(body.error).unwrap_or_else(|| "刷新失败".into()))?;
    let fresh = StoredToken {
        access_token: access,
        refresh_token: body.refresh_token.or(Some(refresh)),
        expires_at: body.expires_in.map(|s| now_unix() + s),
        login: token.login.clone(),
    };
    save_token(app, &fresh)?;
    Ok(fresh)
}

/// 启动检查：有有效令牌返回用户信息（前端直达首页）；令牌失效返回 None。
#[tauri::command]
async fn auth_status(app: AppHandle) -> Option<UserInfo> {
    let mut token = load_token(&app)?;
    if let Some(exp) = token.expires_at {
        if exp <= now_unix() + 60 {
            match refresh_access_token(&app, &token).await {
                Ok(fresh) => token = fresh,
                Err(_) => {
                    clear_token(&app);
                    return None;
                }
            }
        }
    }
    match fetch_user(&token.access_token).await {
        Ok(user) => Some(user),
        Err(e) if e == "unauthorized" => {
            // 授权被撤销等情况：清掉失效令牌，回登录页。
            clear_token(&app);
            None
        }
        // 网络不通时保留令牌：离线先放行进首页看缓存（离线优先设计）。
        Err(_) => Some(UserInfo {
            login: token.login.clone(),
            avatar_url: String::new(),
            name: None,
        }),
    }
}

/// 第一步：向 GitHub 请求设备码，前端展示 user_code 给用户输入。
#[tauri::command]
async fn start_device_login() -> Result<DeviceCode, String> {
    if CLIENT_ID.starts_with("REPLACE_") {
        return Err("尚未配置 GitHub OAuth Client ID（等注册 OAuth App 后填入）".to_string());
    }
    let client = http_client()?;
    let resp = client
        .post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .form(&[("client_id", CLIENT_ID), ("scope", SCOPE)])
        .send()
        .await
        .map_err(|e| format!("请求设备码失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    resp.json::<DeviceCode>()
        .await
        .map_err(|e| format!("解析设备码失败：{e}"))
}

/// 第二步：按 interval 轮询令牌端点，直到用户授权 / 过期 / 拒绝。
/// 成功后保存令牌（登录记住）并返回用户信息。
#[tauri::command]
async fn complete_device_login(
    app: AppHandle,
    device_code: String,
    interval: u64,
    expires_in: u64,
) -> Result<UserInfo, String> {
    let client = http_client()?;
    let deadline = now_unix() + expires_in as i64;
    let mut wait = interval.max(1);
    loop {
        if now_unix() >= deadline {
            return Err("设备码已过期，请重新获取".to_string());
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        // 网络抖动不中断登录：请求或解析失败就等下一轮继续轮询，直到设备码过期。
        let resp = match client
            .post("https://github.com/login/oauth/access_token")
            .header("Accept", "application/json")
            .form(&[
                ("client_id", CLIENT_ID),
                ("device_code", device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => continue,
        };
        let body: TokenResponse = match resp.json().await {
            Ok(b) => b,
            Err(_) => continue,
        };
        if let Some(access) = body.access_token {
            // 授权已成功：先落盘令牌，再拉用户信息（重试 3 次）。
            // 拉取失败也不丢登录：令牌已保存，重开 App 会由 auth_status 补拉。
            let mut token = StoredToken {
                access_token: access.clone(),
                refresh_token: body.refresh_token,
                expires_at: body.expires_in.map(|s| now_unix() + s),
                login: String::new(),
            };
            save_token(&app, &token)?;
            let mut last_err = String::new();
            for attempt in 0..3 {
                if attempt > 0 {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                match fetch_user(&access).await {
                    Ok(user) => {
                        token.login = user.login.clone();
                        let _ = save_token(&app, &token);
                        return Ok(user);
                    }
                    Err(e) => last_err = e,
                }
            }
            return Err(format!(
                "授权成功，但获取用户信息失败（{last_err}）。令牌已保存，请重开 App"
            ));
        }
        match body.error.as_deref() {
            Some("authorization_pending") => {}
            Some("slow_down") => wait += 5,
            Some("expired_token") => return Err("设备码已过期，请重新获取".to_string()),
            Some("access_denied") => return Err("已拒绝授权".to_string()),
            _ => {
                return Err(body
                    .error_description
                    .or(body.error)
                    .unwrap_or_else(|| "登录失败".into()))
            }
        }
    }
}

/// 退出登录：清掉本地令牌。
#[tauri::command]
fn logout(app: AppHandle) {
    clear_token(&app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            auth_status,
            start_device_login,
            complete_device_login,
            logout
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

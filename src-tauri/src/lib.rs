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
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub following: u64,
    #[serde(default)]
    pub public_repos: u64,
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
            followers: 0,
            following: 0,
            public_repos: 0,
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

// ---------- 阶段 2：真实数据（Trending 解析 + 关注动态 + Star） ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TrendingRepo {
    pub full_name: String,
    pub description: String,
    pub language: Option<String>,
    pub language_color: Option<String>,
    pub stars: u64,
    pub forks: u64,
    pub stars_period: u64,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub trend: Vec<u64>,
    #[serde(default)]
    pub starred_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendingResult {
    pub repos: Vec<TrendingRepo>,
    pub cached: bool,
}

fn find_from(s: &str, needle: &str, from: usize) -> Option<usize> {
    s[from..].find(needle).map(|i| i + from)
}

fn between<'a>(s: &'a str, start_needle: &str, end_needle: &str) -> Option<&'a str> {
    let a = s.find(start_needle)? + start_needle.len();
    let b = find_from(s, end_needle, a)?;
    Some(&s[a..b])
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn clean_text(s: &str) -> String {
    let unescaped = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    strip_tags(&unescaped)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_count(s: &str) -> u64 {
    let t: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    t.parse().unwrap_or(0)
}

fn link_count(article: &str, suffix: &str) -> u64 {
    if let Some(pos) = article.find(suffix) {
        if let Some(gt) = find_from(article, ">", pos) {
            if let Some(end) = find_from(article, "</a>", gt) {
                return parse_count(&clean_text(&article[gt + 1..end]));
            }
        }
    }
    0
}

fn parse_trending(html: &str) -> Vec<TrendingRepo> {
    let mut repos = Vec::new();
    let marker = "<article class=\"Box-row\">";
    let mut pos = 0;
    while let Some(start) = find_from(html, marker, pos) {
        let end = find_from(html, "</article>", start).unwrap_or(html.len());
        let a = &html[start..end];
        pos = end;
        let full_name = match between(a, "<h2", "</h2>").and_then(|h| between(h, "href=\"/", "\"")) {
            Some(n) => n.trim().to_string(),
            None => continue,
        };
        if full_name.matches('/').count() != 1 {
            continue;
        }
        let description = between(a, "<p class=\"col-9", "</p>")
            .and_then(|p| p.find('>').map(|i| clean_text(&p[i + 1..])))
            .unwrap_or_default();
        let language = between(a, "itemprop=\"programmingLanguage\">", "</span>")
            .map(clean_text)
            .filter(|l| !l.is_empty());
        let language_color = between(a, "repo-language-color\" style=\"background-color: ", "\"")
            .map(|c| c.trim().to_string());
        repos.push(TrendingRepo {
            full_name,
            description,
            language,
            language_color,
            stars: link_count(a, "/stargazers\""),
            forks: link_count(a, "/forks\""),
            stars_period: between(a, "float-sm-right\">", "</span>")
                .map(|t| parse_count(&clean_text(t)))
                .unwrap_or(0),
            ..Default::default()
        });
    }
    repos
}

const CACHE_FILE: &str = "cache.json";

fn cache_get(app: &AppHandle, key: &str) -> Option<Vec<TrendingRepo>> {
    let store = app.store(CACHE_FILE).ok()?;
    let value = store.get(key)?;
    serde_json::from_value(value).ok()
}

fn cache_set(app: &AppHandle, key: &str, repos: &[TrendingRepo]) {
    if let Ok(store) = app.store(CACHE_FILE) {
        if let Ok(value) = serde_json::to_value(repos) {
            store.set(key, value);
            let _ = store.save();
        }
    }
}

/// 今天的日期字符串（UTC），用于每日快照去重。
fn today_string() -> String {
    let days = now_unix().div_euclid(86400);
    // civil from days（Howard Hinnant 算法）
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// 给仓库补 topics（带本地缓存）和星标趋势（每日快照积累）。
async fn enrich_repos(app: &AppHandle, repos: &mut [TrendingRepo], record_snapshot: bool) {
    let token = load_token(app);
    let client = match http_client() {
        Ok(c) => c,
        Err(_) => return,
    };
    let today = today_string();
    let store = app.store(CACHE_FILE).ok();
    // topics：先查缓存，缺的并行拉
    let mut missing: Vec<String> = Vec::new();
    for r in repos.iter_mut() {
        let key = format!("topics:{}", r.full_name);
        if let Some(topics) = store
            .as_ref()
            .and_then(|s| s.get(&key))
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        {
            r.topics = topics;
        } else {
            missing.push(r.full_name.clone());
        }
    }
    if let Some(token) = &token {
        let mut set = tokio::task::JoinSet::new();
        for name in missing {
            let client = client.clone();
            let access = token.access_token.clone();
            set.spawn(async move {
                let resp = client
                    .get(format!("https://api.github.com/repos/{name}"))
                    .bearer_auth(&access)
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await
                    .ok()?;
                let v: serde_json::Value = resp.json().await.ok()?;
                let topics: Vec<String> = v["topics"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|t| t.as_str().map(|s| s.to_string()))
                            .take(3)
                            .collect()
                    })
                    .unwrap_or_default();
                Some((name, topics))
            });
        }
        let mut fetched: Vec<(String, Vec<String>)> = Vec::new();
        while let Some(joined) = set.join_next().await {
            if let Ok(Some(pair)) = joined {
                fetched.push(pair);
            }
        }
        for r in repos.iter_mut() {
            if let Some((_, topics)) = fetched.iter().find(|(n, _)| n == &r.full_name) {
                r.topics = topics.clone();
                if let Some(s) = &store {
                    if let Ok(v) = serde_json::to_value(topics) {
                        s.set(format!("topics:{}", r.full_name), v);
                    }
                }
            }
        }
        if let Some(s) = &store {
            let _ = s.save();
        }
    }
    // 趋势：每日快照（同一天只记一次），不足 2 点时用周期增量补两点
    if let Some(s) = &store {
        for r in repos.iter_mut() {
            let key = format!("snap:{}", r.full_name);
            let mut snaps: Vec<(String, u64)> = s
                .get(&key)
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if record_snapshot && snaps.last().map(|(d, _)| d.as_str()) != Some(today.as_str()) {
                snaps.push((today.clone(), r.stars));
                if snaps.len() > 30 {
                    snaps.drain(..snaps.len() - 30);
                }
                if let Ok(v) = serde_json::to_value(&snaps) {
                    s.set(&key, v);
                }
            }
            let mut trend: Vec<u64> = snaps.iter().map(|(_, v)| *v).collect();
            if trend.len() < 2 {
                trend = vec![r.stars.saturating_sub(r.stars_period), r.stars];
            }
            if trend.len() > 8 {
                trend = trend[trend.len() - 8..].to_vec();
            }
            r.trend = trend;
        }
        let _ = s.save();
    }
}

/// 拉取 GitHub Trending（无官方 API，解析官方页面）。网络失败时返回离线缓存。
#[tauri::command]
async fn fetch_trending(
    app: AppHandle,
    period: String,
    language: String,
) -> Result<TrendingResult, String> {
    let period = match period.as_str() {
        "weekly" | "monthly" => period.as_str(),
        _ => "daily",
    };
    let lang_path = if language.is_empty() || language == "all" {
        String::new()
    } else {
        format!("/{}", language.to_lowercase())
    };
    let url = format!("https://github.com/trending{lang_path}?since={period}");
    let cache_key = format!("trending:{period}:{language}");
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/120 Mobile Safari/537.36")
        .build()
        .map_err(|e| e.to_string())?;
    let fetched = async {
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("请求 Trending 失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GitHub 返回 {}", resp.status()));
        }
        let html = resp.text().await.map_err(|e| format!("读取页面失败：{e}"))?;
        let repos = parse_trending(&html);
        if repos.is_empty() {
            return Err("解析 Trending 失败（页面结构可能变了）".to_string());
        }
        Ok(repos)
    }
    .await;
    match fetched {
        Ok(mut repos) => {
            enrich_repos(&app, &mut repos, period == "daily").await;
            cache_set(&app, &cache_key, &repos);
            Ok(TrendingResult { repos, cached: false })
        }
        Err(e) => match cache_get(&app, &cache_key) {
            Some(repos) => Ok(TrendingResult { repos, cached: true }),
            None => Err(e),
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityItem {
    pub actor: String,
    pub actor_avatar: String,
    pub action: String,
    pub repo: String,
    pub note: String,
    pub time_text: String,
    pub kind: String,    // release / star / other
    pub version: String, // 发版时的版本号
}

fn relative_time(created_at: &str) -> String {
    // 解析 RFC3339（2026-12-21T09:00:00Z）为 Unix 秒（不处理时区偏移，GitHub 返回 Z）
    let parse = |s: &str| -> Option<i64> {
        let (date, time) = s.split_once('T')?;
        let mut d = date.split('-');
        let (y, mo, da) = (
            d.next()?.parse::<i64>().ok()?,
            d.next()?.parse::<i64>().ok()?,
            d.next()?.parse::<i64>().ok()?,
        );
        let t = time.trim_end_matches('Z');
        let mut tp = t.split(':');
        let (h, mi, sec) = (
            tp.next()?.parse::<i64>().ok()?,
            tp.next()?.parse::<i64>().ok()?,
            tp.next()?.parse::<i64>().ok()?,
        );
        // days since epoch（Howard Hinnant 算法）
        let yy = if mo <= 2 { y - 1 } else { y };
        let era = if yy >= 0 { yy } else { yy - 399 } / 400;
        let yoe = yy - era * 400;
        let mp = (mo + 9) % 12;
        let doy = (153 * mp + 2) / 5 + da - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;
        Some(days * 86400 + h * 3600 + mi * 60 + sec)
    };
    let Some(ts) = parse(created_at) else {
        return String::new();
    };
    let diff = (now_unix() - ts).max(0);
    if diff < 3600 {
        format!("{} 分钟前", (diff / 60).max(1))
    } else if diff < 86400 {
        format!("{} 小时前", diff / 3600)
    } else if diff < 86400 * 30 {
        format!("{} 天前", diff / 86400)
    } else {
        format!("{} 个月前", diff / (86400 * 30))
    }
}

/// 关注动态：当前用户 received_events。
#[tauri::command]
async fn fetch_activity(app: AppHandle) -> Result<Vec<ActivityItem>, String> {
    let token = load_token(&app).ok_or("未登录")?;
    let client = http_client()?;
    let resp = client
        .get(format!(
            "https://api.github.com/users/{}/received_events?per_page=30",
            token.login
        ))
        .bearer_auth(&token.access_token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("请求动态失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    let events: Vec<serde_json::Value> = resp
        .json()
        .await
        .map_err(|e| format!("解析动态失败：{e}"))?;
    let mut items = Vec::new();
    for ev in events {
        let ty = ev["type"].as_str().unwrap_or("");
        let payload = &ev["payload"];
        let (action, note, kind, version) = match ty {
            "WatchEvent" => ("Star 了".to_string(), String::new(), "star", String::new()),
            "ForkEvent" => ("Fork 了".to_string(), String::new(), "other", String::new()),
            "CreateEvent" => match payload["ref_type"].as_str() {
                Some("repository") => ("创建了仓库".to_string(), String::new(), "other", String::new()),
                Some("tag") => (
                    "创建了标签".to_string(),
                    payload["ref"].as_str().unwrap_or("").to_string(),
                    "other",
                    String::new(),
                ),
                _ => ("创建了分支".to_string(), String::new(), "other", String::new()),
            },
            "PushEvent" => ("推送了代码".to_string(), String::new(), "other", String::new()),
            "ReleaseEvent" => (
                "发布了新版本".to_string(),
                payload["release"]["name"].as_str().unwrap_or("").to_string(),
                "release",
                payload["release"]["tag_name"].as_str().unwrap_or("").to_string(),
            ),
            "IssuesEvent" => ("提了 Issue".to_string(), String::new(), "other", String::new()),
            "IssueCommentEvent" => ("评论了 Issue".to_string(), String::new(), "other", String::new()),
            "PullRequestEvent" => ("提了 PR".to_string(), String::new(), "other", String::new()),
            "PublicEvent" => ("公开了仓库".to_string(), String::new(), "other", String::new()),
            "MemberEvent" => ("添加了协作者".to_string(), String::new(), "other", String::new()),
            _ => continue,
        };
        items.push(ActivityItem {
            actor: ev["actor"]["login"].as_str().unwrap_or("").to_string(),
            actor_avatar: ev["actor"]["avatar_url"].as_str().unwrap_or("").to_string(),
            action,
            repo: ev["repo"]["name"].as_str().unwrap_or("").to_string(),
            note,
            time_text: relative_time(ev["created_at"].as_str().unwrap_or("")),
            kind: kind.to_string(),
            version,
        });
    }
    Ok(items)
}

/// 我的 Star 列表（收藏页数据源）。
#[tauri::command]
async fn fetch_starred(app: AppHandle) -> Result<Vec<TrendingRepo>, String> {
    let token = load_token(&app).ok_or("未登录")?;
    let client = http_client()?;
    let resp = client
        .get("https://api.github.com/user/starred?per_page=50&sort=created&direction=desc")
        .bearer_auth(&token.access_token)
        .header("Accept", "application/vnd.github.star+json")
        .send()
        .await
        .map_err(|e| format!("请求收藏失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    let items: Vec<serde_json::Value> = resp
        .json()
        .await
        .map_err(|e| format!("解析收藏失败：{e}"))?;
    let mut repos: Vec<TrendingRepo> = items
        .iter()
        .map(|item| {
            let r = &item["repo"];
            let starred_at = item["starred_at"].as_str().unwrap_or("");
            let rel = relative_time(starred_at);
            TrendingRepo {
                full_name: r["full_name"].as_str().unwrap_or("").to_string(),
                description: r["description"].as_str().unwrap_or("").to_string(),
                language: r["language"].as_str().map(|s| s.to_string()),
                language_color: None,
                stars: r["stargazers_count"].as_u64().unwrap_or(0),
                forks: r["forks_count"].as_u64().unwrap_or(0),
                stars_period: 0,
                topics: r["topics"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|t| t.as_str().map(|s| s.to_string()))
                            .take(3)
                            .collect()
                    })
                    .unwrap_or_default(),
                trend: Vec::new(),
                starred_text: if rel.is_empty() {
                    String::new()
                } else {
                    format!("{rel}收藏")
                },
            }
        })
        .collect();
    enrich_repos(&app, &mut repos, false).await;
    Ok(repos)
}

/// 给仓库 Star / 取消 Star。
#[tauri::command]
async fn set_star(app: AppHandle, full_name: String, starred: bool) -> Result<bool, String> {
    let token = load_token(&app).ok_or("未登录")?;
    let client = http_client()?;
    let url = format!("https://api.github.com/user/starred/{full_name}");
    let req = if starred {
        client.put(&url)
    } else {
        client.delete(&url)
    };
    let resp = req
        .bearer_auth(&token.access_token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Star 操作失败：{e}"))?;
    if resp.status().is_success() {
        Ok(starred)
    } else {
        Err(format!("GitHub 返回 {}", resp.status()))
    }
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
            logout,
            fetch_trending,
            fetch_activity,
            fetch_starred,
            set_star
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

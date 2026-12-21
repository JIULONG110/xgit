use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

// ---------- Tauri invoke 桥（withGlobalTauri） ----------

async fn invoke<T: DeserializeOwned>(cmd: &str, args: serde_json::Value) -> Result<T, String> {
    let window = web_sys::window().ok_or_else(|| "no window".to_string())?;
    let tauri = js_sys::Reflect::get(&window, &JsValue::from_str("__TAURI__"))
        .map_err(|_| "Tauri 桥不可用（浏览器预览模式）".to_string())?;
    if tauri.is_undefined() || tauri.is_null() {
        return Err("Tauri 桥不可用（浏览器预览模式）".to_string());
    }
    let core = js_sys::Reflect::get(&tauri, &JsValue::from_str("core"))
        .map_err(|_| "Tauri core 不可用".to_string())?;
    let invoke_fn = js_sys::Reflect::get(&core, &JsValue::from_str("invoke"))
        .map_err(|_| "Tauri invoke 不可用".to_string())?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "Tauri invoke 不是函数".to_string())?;
    let args_js = serde_wasm_bindgen::to_value(&args).map_err(|e| e.to_string())?;
    let promise = invoke_fn
        .call2(&core, &JsValue::from_str(cmd), &args_js)
        .map_err(|e| format!("{e:?}"))?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "invoke 未返回 Promise".to_string())?;
    let result = JsFuture::from(promise).await.map_err(|e| {
        e.as_string()
            .unwrap_or_else(|| format!("{e:?}"))
    })?;
    serde_wasm_bindgen::from_value(result).map_err(|e| e.to_string())
}

// ---------- 与 Rust 核心约定的数据结构 ----------

#[derive(Debug, Clone, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, PartialEq)]
enum AuthState {
    Loading,
    LoggedOut,
    LoggedIn(UserInfo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Activity,
    Favorites,
    Profile,
}

// ---------- 真实数据（阶段 2：Trending 解析 + 关注动态 + Star） ----------

#[derive(Debug, Clone, Deserialize, Default)]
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

#[derive(Debug, Clone, Deserialize)]
pub struct TrendingResult {
    pub repos: Vec<TrendingRepo>,
    pub cached: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ActivityItem {
    pub actor: String,
    pub actor_avatar: String,
    pub action: String,
    pub repo: String,
    pub note: String,
    pub time_text: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub version: String,
}

fn fmt_count(n: u64) -> String {
    if n >= 1000 {
        let v = n as f64 / 1000.0;
        if v >= 100.0 {
            format!("{v:.0}k")
        } else {
            format!("{v:.1}k")
        }
    } else {
        n.to_string()
    }
}

fn fmt_full(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn lang_color_fallback(lang: &str) -> &'static str {
    match lang {
        "Rust" => "#dea584",
        "Python" => "#3572a5",
        "TypeScript" => "#3178c6",
        "JavaScript" => "#f1e05a",
        "Go" => "#00add8",
        "Java" => "#b07219",
        "Kotlin" => "#a97bff",
        "Swift" => "#f05138",
        "C" => "#555555",
        "C++" => "#f34b7d",
        _ => "#8b949e",
    }
}

// ---------- 小组件 ----------

const TREND_COLORS: [&str; 5] = ["#f5c542", "#5aa2ff", "#a78bfa", "#2ee6a8", "#f472b6"];

fn sparkline(points: &[u64], color: &str) -> impl IntoView {
    let pts: Vec<f64> = if points.len() < 2 {
        vec![0.0, 1.0]
    } else {
        points.iter().map(|v| *v as f64).collect()
    };
    let max = pts.iter().cloned().fold(0.0_f64, f64::max);
    let min = pts.iter().cloned().fold(f64::MAX, f64::min);
    let range = if max - min < f64::EPSILON { 1.0 } else { max - min };
    let w = 110.0;
    let h = 52.0;
    let step = w / (pts.len() - 1) as f64;
    let coords: Vec<String> = pts
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = i as f64 * step;
            let y = h - 3.0 - (v - min) / range * (h - 8.0);
            format!("{x:.1},{y:.1}")
        })
        .collect();
    let line = coords.join(" ");
    let area = format!("0,{h} {} {w},{h}", coords.join(" "));
    let color = color.to_string();
    view! {
        <svg class="spark" viewBox="0 0 110 52" preserveAspectRatio="none">
            <polygon points=area fill=color.clone() opacity="0.14" />
            <polyline points=line fill="none" stroke=color stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" />
        </svg>
    }
}

fn x_logo(size: u32) -> impl IntoView {
    view! {
        <svg width=size height=size viewBox="0 0 48 48" fill="none">
            <defs>
                <linearGradient id="xg" x1="0" y1="0" x2="48" y2="48">
                    <stop offset="0" stop-color="#5aa2ff" />
                    <stop offset="1" stop-color="#a855f7" />
                </linearGradient>
            </defs>
            <path d="M10 8 L38 40" stroke="url(#xg)" stroke-width="7" stroke-linecap="round" />
            <path d="M38 8 L26 22 L14 34" stroke="url(#xg)" stroke-width="5" stroke-linecap="round" fill="none" opacity="0.85" />
            <circle cx="38" cy="8" r="3.4" fill="#5aa2ff" />
            <circle cx="26" cy="22" r="3" fill="#7c8cff" />
            <circle cx="14" cy="34" r="3.4" fill="#a855f7" />
        </svg>
    }
}

fn icon_home() -> impl IntoView {
    view! { <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5" /><path d="M5 9.5V21h14V9.5" /></svg> }
}
fn icon_activity() -> impl IntoView {
    view! { <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="2.2" /><path d="M7.5 7.5a6.4 6.4 0 0 0 0 9M16.5 7.5a6.4 6.4 0 0 1 0 9M4.8 4.8a10.2 10.2 0 0 0 0 14.4M19.2 4.8a10.2 10.2 0 0 1 0 14.4" /></svg> }
}
fn icon_bookmark() -> impl IntoView {
    view! { <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12v18l-6-4.2L6 21z" /></svg> }
}
fn icon_profile() -> impl IntoView {
    view! { <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4" /><path d="M4 21c1.4-3.6 4.4-5.4 8-5.4s6.6 1.8 8 5.4" /></svg> }
}
fn icon_search() -> impl IntoView {
    view! { <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.8-3.8" /></svg> }
}
fn icon_bell() -> impl IntoView {
    view! { <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M18 9a6 6 0 1 0-12 0c0 6-2.5 7-2.5 7h17S18 15 18 9" /><path d="M10 20a2.2 2.2 0 0 0 4 0" /></svg> }
}
fn icon_gear() -> impl IntoView {
    view! { <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3.2" /><path d="M19.4 15a1.7 1.7 0 0 0 .34 1.87l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06A1.7 1.7 0 0 0 15 19.4a1.7 1.7 0 0 0-1 1.55V21a2 2 0 1 1-4 0v-.09A1.7 1.7 0 0 0 9 19.4a1.7 1.7 0 0 0-1.87.34l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.7 1.7 0 0 0 4.6 15a1.7 1.7 0 0 0-1.55-1H3a2 2 0 1 1 0-4h.09A1.7 1.7 0 0 0 4.6 9a1.7 1.7 0 0 0-.34-1.87l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.7 1.7 0 0 0 9 4.6a1.7 1.7 0 0 0 1-1.55V3a2 2 0 1 1 4 0v.09a1.7 1.7 0 0 0 1 1.51 1.7 1.7 0 0 0 1.87-.34l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.7 1.7 0 0 0 19.4 9c.24.6.86 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.7 1.7 0 0 0-1.51 1z" /></svg> }
}

fn star_toggle(full_name: String, starred_set: RwSignal<Vec<String>>) {
    let now_starred = starred_set.get().contains(&full_name);
    spawn_local(async move {
        let args = serde_json::json!({ "fullName": full_name, "starred": !now_starred });
        if invoke::<bool>("set_star", args).await.is_ok() {
            starred_set.update(|v| {
                if now_starred {
                    v.retain(|x| x != &full_name);
                } else if !v.contains(&full_name) {
                    v.push(full_name.clone());
                }
            });
        }
    });
}

fn open_url(url: String) {
    spawn_local(async move {
        let _ = invoke::<serde_json::Value>(
            "plugin:opener|open_url",
            serde_json::json!({ "url": url }),
        )
        .await;
    });
}

/// 首页卡片（按设计图：右上 Star 药丸带星数、右侧趋势线、标签、统计行）
#[component]
fn RepoCard(
    repo: TrendingRepo,
    starred_set: RwSignal<Vec<String>>,
    period_label: &'static str,
    top: bool,
    index: usize,
) -> impl IntoView {
    let full_name = repo.full_name.clone();
    let (owner, name) = match full_name.split_once('/') {
        Some((o, n)) => (o.to_string(), n.to_string()),
        None => (full_name.clone(), String::new()),
    };
    let avatar_url = format!("https://github.com/{owner}.png?size=80");
    let lang = repo.language.clone().unwrap_or_default();
    let lang_color = repo
        .language_color
        .clone()
        .unwrap_or_else(|| lang_color_fallback(&lang).to_string());
    let is_starred = {
        let full_name = full_name.clone();
        move || starred_set.get().contains(&full_name)
    };
    let is_starred_text = {
        let full_name = full_name.clone();
        move || starred_set.get().contains(&full_name)
    };
    let toggle = {
        let full_name = full_name.clone();
        move |ev: leptos::ev::MouseEvent| {
            ev.stop_propagation();
            star_toggle(full_name.clone(), starred_set);
        }
    };
    let open_repo = {
        let url = format!("https://github.com/{full_name}");
        move |_| open_url(url.clone())
    };
    let trend_color = TREND_COLORS[index % TREND_COLORS.len()];
    let stars_text = fmt_count(repo.stars);
    view! {
        <article class="repo-card" on:click=open_repo>
            {top.then(|| view! { <span class="top-ribbon">"👑 今日第一"</span> })}
            <div class="repo-head">
                <img class="repo-avatar-sq" src=avatar_url alt="" />
                <span class="repo-name">{name}</span>
                <span class="repo-public">"· Public"</span>
                <button class=move || if is_starred() { "star-pill starred" } else { "star-pill" } on:click=toggle>
                    {move || if is_starred_text() { "★" } else { "☆" }} " Star " {stars_text.clone()}
                </button>
            </div>
            <div class="repo-body">
                <div class="repo-left">
                    <p class="repo-desc">{repo.description.clone()}</p>
                    {(!repo.topics.is_empty()).then(|| view! {
                        <div class="repo-tags">
                            {repo.topics.iter().map(|t| view! { <span class="tag">{t.clone()}</span> }).collect::<Vec<_>>()}
                        </div>
                    })}
                </div>
                <div class="repo-trend">{sparkline(&repo.trend, trend_color)}</div>
            </div>
            <div class="repo-stats">
                <span>"☆ " {fmt_count(repo.stars)}</span>
                <span>"⑂ " {fmt_count(repo.forks)}</span>
                {(!lang.is_empty()).then(|| view! {
                    <span class="lang"><i style=format!("background:{lang_color}")></i>{lang.clone()}</span>
                })}
                {(repo.stars_period > 0).then(|| view! {
                    <span class="today">"▲ " {period_label} " +" {fmt_full(repo.stars_period)}</span>
                })}
            </div>
        </article>
    }
}

/// 收藏卡片（按设计图：owner / repo 蓝字、金色书签、收藏时间）
#[component]
fn FavCard(repo: TrendingRepo, starred_set: RwSignal<Vec<String>>, index: usize) -> impl IntoView {
    let full_name = repo.full_name.clone();
    let (owner, name) = match full_name.split_once('/') {
        Some((o, n)) => (o.to_string(), n.to_string()),
        None => (full_name.clone(), String::new()),
    };
    let avatar_url = format!("https://github.com/{owner}.png?size=80");
    let open_repo = {
        let url = format!("https://github.com/{full_name}");
        move |_| open_url(url.clone())
    };
    let unstar = {
        let full_name = full_name.clone();
        move |ev: leptos::ev::MouseEvent| {
            ev.stop_propagation();
            star_toggle(full_name.clone(), starred_set);
        }
    };
    let trend_color = TREND_COLORS[index % TREND_COLORS.len()];
    view! {
        <article class="repo-card" on:click=open_repo>
            <div class="repo-head">
                <img class="repo-avatar-sq" src=avatar_url alt="" />
                <span class="repo-name">{owner} " / " <span class="repo-name-blue">{name}</span></span>
                <span class="public-pill">"Public"</span>
                <button class="fav-bookmark" on:click=unstar title="取消 Star">"🔖"</button>
            </div>
            <div class="repo-body">
                <div class="repo-left">
                    <p class="repo-desc">{repo.description.clone()}</p>
                    {(!repo.topics.is_empty()).then(|| view! {
                        <div class="repo-tags">
                            {repo.topics.iter().map(|t| view! { <span class="tag">{t.clone()}</span> }).collect::<Vec<_>>()}
                        </div>
                    })}
                </div>
                <div class="repo-trend">{sparkline(&repo.trend, trend_color)}</div>
            </div>
            <div class="repo-stats">
                <span>"☆ " {fmt_count(repo.stars)}</span>
                <span>"⑂ " {fmt_count(repo.forks)}</span>
                <span class="fav-time">{repo.starred_text.clone()}</span>
            </div>
        </article>
    }
}

// ---------- 页面 ----------

#[component]
fn HomePage() -> impl IntoView {
    let period = RwSignal::new(0usize);
    let lang = RwSignal::new(0usize);
    let repos = RwSignal::new(Vec::<TrendingRepo>::new());
    let loading = RwSignal::new(true);
    let error = RwSignal::new(None::<String>);
    let cached = RwSignal::new(false);
    let starred_set = RwSignal::new(Vec::<String>::new());
    let searching = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let periods = ["今日", "本周", "本月"];
    let period_keys = ["daily", "weekly", "monthly"];
    let period_labels = ["今日", "本周", "本月"];
    let langs = ["+ 全部", "TypeScript", "Python", "Go", "Rust", "Swift", "Kotlin"];
    let lang_keys = ["all", "typescript", "python", "go", "rust", "swift", "kotlin"];

    let load = move || {
        loading.set(true);
        error.set(None);
        let p = period_keys[period.get()];
        let l = lang_keys[lang.get()];
        spawn_local(async move {
            let args = serde_json::json!({ "period": p, "language": l });
            match invoke::<TrendingResult>("fetch_trending", args).await {
                Ok(result) => {
                    cached.set(result.cached);
                    repos.set(result.repos);
                }
                Err(e) => error.set(Some(e)),
            }
            loading.set(false);
        });
    };
    load();
    spawn_local(async move {
        if let Ok(starred) = invoke::<Vec<TrendingRepo>>("fetch_starred", serde_json::json!({})).await {
            starred_set.set(starred.iter().map(|r| r.full_name.clone()).collect());
        }
    });

    view! {
        <section class="page">
            <header class="home-header">
                <div class="brand">
                    {x_logo(34)}
                    <div>
                        <h1 class="wordmark">"Xgit"</h1>
                        <p class="subtitle">"每日热门 · 发现优质开源"</p>
                    </div>
                </div>
                <button class="icon-btn" aria-label="搜索" on:click=move |_| searching.set(!searching.get())>{icon_search()}</button>
            </header>
            {move || searching.get().then(|| view! {
                <div class="search-box">
                    <input
                        class="search-input"
                        placeholder="搜索当前榜单…"
                        prop:value=move || query.get()
                        on:input=move |ev| query.set(event_target_value(&ev))
                    />
                </div>
            })}
            <div class="overview-strip">
                <span class="flame">"🔥"</span>
                {move || {
                    let list = repos.get();
                    let total: u64 = list.iter().map(|r| r.stars_period).sum();
                    view! {
                        <span>{periods[period.get()]} " " <b class="orange">{list.len()}</b> " 个热门仓库 · 新增星标 " <b>{fmt_count(total)}</b></span>
                    }
                }}
                <span class="overview-arrow">"›"</span>
            </div>
            <div class="segmented">
                {periods.iter().enumerate().map(|(i, p)| view! {
                    <button
                        class=move || if period.get() == i { "seg active" } else { "seg" }
                        on:click=move |_| { period.set(i); load(); }
                    >{*p}</button>
                }).collect::<Vec<_>>()}
            </div>
            <div class="chip-row">
                {langs.iter().enumerate().map(|(i, l)| view! {
                    <button
                        class=move || if lang.get() == i { "chip active" } else { "chip" }
                        on:click=move |_| { lang.set(i); load(); }
                    >{*l}</button>
                }).collect::<Vec<_>>()}
            </div>
            {move || cached.get().then(|| view! { <p class="sample-note">"网络不通，正在显示离线缓存"</p> })}
            {move || loading.get().then(|| view! { <p class="loading-note">"正在拉取 GitHub 热榜…"</p> })}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            <div class="repo-list">
                {move || {
                    let q = query.get().to_lowercase();
                    repos.get().into_iter().enumerate()
                        .filter(|(_, r)| q.is_empty() || r.full_name.to_lowercase().contains(&q) || r.description.to_lowercase().contains(&q))
                        .map(|(i, r)| view! {
                            <RepoCard repo=r starred_set=starred_set period_label=period_labels[period.get()] top={i == 0 && period.get() == 0} index=i />
                        }).collect::<Vec<_>>()
                }}
            </div>
        </section>
    }
}

#[component]
fn ActivityPage() -> impl IntoView {
    let items = RwSignal::new(Vec::<ActivityItem>::new());
    let loading = RwSignal::new(true);
    let error = RwSignal::new(None::<String>);
    let filter = RwSignal::new(0usize);
    let filters = ["全部", "发版", "关注"];
    spawn_local(async move {
        match invoke::<Vec<ActivityItem>>("fetch_activity", serde_json::json!({})).await {
            Ok(list) => items.set(list),
            Err(e) => error.set(Some(e)),
        }
        loading.set(false);
    });
    view! {
        <section class="page">
            <header class="page-head">
                <h1 class="page-title-big">"动态"</h1>
                <div class="head-icons">
                    <span class="head-icon">{icon_search()}</span>
                    <span class="head-icon">{icon_bell()}<i class="bell-dot"></i></span>
                </div>
            </header>
            <div class="chip-row">
                {filters.iter().enumerate().map(|(i, f)| view! {
                    <button
                        class=move || if filter.get() == i { "chip active" } else { "chip" }
                        on:click=move |_| filter.set(i)
                    >{*f}</button>
                }).collect::<Vec<_>>()}
            </div>
            {move || loading.get().then(|| view! { <p class="loading-note">"正在拉取关注动态…"</p> })}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            {move || (!loading.get() && items.get().is_empty() && error.get().is_none()).then(|| view! {
                <p class="loading-note">"暂无动态，关注一些开发者后这里会有更新"</p>
            })}
            <div class="activity-list">
                {move || items.get().into_iter()
                    .filter(|a| match filter.get() { 1 => a.kind == "release", 2 => a.kind != "release", _ => true })
                    .map(|a| {
                        let repo_url = format!("https://github.com/{}", a.repo);
                        view! {
                    <article class="activity-card">
                        <div class="activity-head">
                            <img class="activity-avatar" src=a.actor_avatar.clone() alt="" />
                            <span class="activity-actor">{a.actor.clone()}</span>
                            <span class="activity-action">{a.action.clone()}</span>
                            <span class="activity-time">{a.time_text.clone()}</span>
                        </div>
                        <div class="activity-repo-row">
                            <button class="repo-pill" on:click=move |_| open_url(repo_url.clone())>
                                <span class="repo-pill-icon">"⑂"</span>{a.repo.clone()}
                            </button>
                            {(!a.version.is_empty()).then(|| view! { <span class="version-pill">"🏷 " {a.version.clone()}</span> })}
                        </div>
                        {(!a.note.is_empty()).then(|| view! { <p class="activity-note">{a.note.clone()}</p> })}
                    </article>
                        }
                    }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn FavoritesPage() -> impl IntoView {
    let repos = RwSignal::new(Vec::<TrendingRepo>::new());
    let loading = RwSignal::new(true);
    let error = RwSignal::new(None::<String>);
    let starred_set = RwSignal::new(Vec::<String>::new());
    let query = RwSignal::new(String::new());
    spawn_local(async move {
        match invoke::<Vec<TrendingRepo>>("fetch_starred", serde_json::json!({})).await {
            Ok(list) => {
                starred_set.set(list.iter().map(|r| r.full_name.clone()).collect());
                repos.set(list);
            }
            Err(e) => error.set(Some(e)),
        }
        loading.set(false);
    });
    view! {
        <section class="page">
            <header class="fav-brand">
                <span class="brand-small">{x_logo(24)}<b>"Xgit"</b></span>
                <span class="head-icon">{icon_bell()}</span>
            </header>
            <div class="fav-title-row">
                <h1 class="page-title-big">"收藏"</h1>
                <span class="count-pill">{move || repos.get().len()}</span>
                <span class="sort-label">"⇅ 最近收藏"</span>
            </div>
            <div class="search-box">
                <input
                    class="search-input"
                    placeholder="搜索收藏的仓库…"
                    prop:value=move || query.get()
                    on:input=move |ev| query.set(event_target_value(&ev))
                />
            </div>
            {move || loading.get().then(|| view! { <p class="loading-note">"正在拉取我的 Star…"</p> })}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            {move || (!loading.get() && repos.get().is_empty() && error.get().is_none()).then(|| view! {
                <p class="loading-note">"还没有 Star 过仓库，去首页点 Star 吧"</p>
            })}
            <div class="repo-list">
                {move || {
                    let q = query.get().to_lowercase();
                    repos.get().into_iter().enumerate()
                        .filter(|(_, r)| q.is_empty() || r.full_name.to_lowercase().contains(&q) || r.description.to_lowercase().contains(&q))
                        .map(|(i, r)| view! { <FavCard repo=r starred_set=starred_set index=i /> })
                        .collect::<Vec<_>>()
                }}
            </div>
        </section>
    }
}

#[component]
fn ProfilePage(user: UserInfo, auth: RwSignal<AuthState>, tab: RwSignal<Tab>) -> impl IntoView {
    let display_name = user.name.clone().unwrap_or_else(|| user.login.clone());
    let star_count = RwSignal::new(None::<usize>);
    spawn_local(async move {
        if let Ok(list) = invoke::<Vec<TrendingRepo>>("fetch_starred", serde_json::json!({})).await {
            star_count.set(Some(list.len()));
        }
    });
    let logout = move |_| {
        spawn_local(async move {
            let _ = invoke::<serde_json::Value>("logout", serde_json::json!({})).await;
            auth.set(AuthState::LoggedOut);
        });
    };
    view! {
        <section class="page">
            <header class="page-head">
                <h1 class="page-title-big">"我的"</h1>
                <span class="head-icon">{icon_gear()}</span>
            </header>
            <div class="profile-card">
                <div class="profile-head">
                    <img class="profile-avatar-img" src=user.avatar_url.clone() alt="" />
                    <div>
                        <div class="profile-name">{user.login.clone()}</div>
                        <div class="profile-sub">{display_name} " · GitHub 已登录"</div>
                    </div>
                    <span class="profile-arrow">"›"</span>
                </div>
                <div class="profile-stats">
                    <div><b>{move || star_count.get().map(|n| n.to_string()).unwrap_or_else(|| "–".to_string())}</b><span>"收藏"</span></div>
                    <div><b>{fmt_count(user.followers)}</b><span>"粉丝"</span></div>
                    <div><b>{fmt_count(user.following)}</b><span>"关注"</span></div>
                </div>
            </div>
            <nav class="menu-list">
                <button class="menu-item" on:click=move |_| tab.set(Tab::Favorites)>
                    <span class="menu-icon mi-blue">{icon_bookmark()}</span><span>"我的收藏"</span>
                    <span class="menu-count">{move || star_count.get().map(|n| format!("{n} ›")).unwrap_or_else(|| "›".to_string())}</span>
                </button>
                <button class="menu-item" on:click=move |_| tab.set(Tab::Home)>
                    <span class="menu-icon mi-orange">"🏆"</span><span>"历史榜单"</span><span class="menu-count">"›"</span>
                </button>
                <button class="menu-item" on:click=move |_| tab.set(Tab::Activity)>
                    <span class="menu-icon mi-green">"👥"</span><span>"关注动态"</span><span class="menu-count">"›"</span>
                </button>
                <button class="menu-item">
                    <span class="menu-icon mi-gray">{icon_gear()}</span><span>"设置"</span><span class="menu-count">"›"</span>
                </button>
            </nav>
            <button class="logout-btn" on:click=logout>"⏻ 退出登录"</button>
            <p class="version">"Xgit v0.2.1 · 阶段 2"</p>
        </section>
    }
}

#[component]
fn LoginPage(auth: RwSignal<AuthState>) -> impl IntoView {
    let device = RwSignal::new(None::<DeviceCode>);
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);

    let start = move |_| {
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match invoke::<DeviceCode>("start_device_login", serde_json::json!({})).await {
                Ok(code) => {
                    let args = serde_json::json!({
                        "deviceCode": code.device_code,
                        "interval": code.interval,
                        "expiresIn": code.expires_in,
                    });
                    device.set(Some(code));
                    match invoke::<UserInfo>("complete_device_login", args).await {
                        Ok(user) => auth.set(AuthState::LoggedIn(user)),
                        Err(e) => {
                            error.set(Some(e));
                            device.set(None);
                        }
                    }
                }
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
        });
    };

    view! {
        <section class="login-page">
            <div class="login-logo"><span class="x-mark">"X"</span></div>
            <h1 class="login-title">"Xgit"</h1>
            <p class="login-sub">"刷 GitHub 每日热门"</p>
            {move || match device.get() {
                Some(code) => {
                    let uri = code.verification_uri.clone();
                    let uri_btn = uri.clone();
                    let open_browser = move |_| {
                        let uri = uri_btn.clone();
                        spawn_local(async move {
                            let _ = invoke::<serde_json::Value>(
                                "plugin:opener|open_url",
                                serde_json::json!({ "url": uri }),
                            )
                            .await;
                        });
                    };
                    view! {
                    <div class="device-box">
                        <p>"在浏览器打开"</p>
                        <p class="device-uri">{uri}</p>
                        <button class="login-btn" on:click=open_browser>"打开浏览器授权"</button>
                        <p>"输入下面的代码完成授权："</p>
                        <p class="device-code">{code.user_code.clone()}</p>
                        <p class="waiting">"等待授权中… 授权后自动进入首页"</p>
                    </div>
                    }
                }.into_any(),
                None => view! {
                    <button class="login-btn" on:click=start disabled=move || busy.get()>
                        {move || if busy.get() { "正在获取设备码…" } else { "使用 GitHub 登录" }}
                    </button>
                }.into_any(),
            }}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            <p class="login-note">"登录一次即记住，下次打开直接进首页。权限仅读资料与给公开仓库点 Star。"</p>
        </section>
    }
}

// ---------- 根组件 ----------

#[component]
pub fn App() -> impl IntoView {
    let auth = RwSignal::new(AuthState::Loading);
    let tab = RwSignal::new(Tab::Home);

    // 启动检查：有有效 token 直接进首页（登录记住）
    spawn_local(async move {
        match invoke::<Option<UserInfo>>("auth_status", serde_json::json!({})).await {
            Ok(Some(user)) => auth.set(AuthState::LoggedIn(user)),
            _ => auth.set(AuthState::LoggedOut),
        }
    });

    view! {
        <main class="app-shell">
            {move || match auth.get() {
                AuthState::Loading => view! {
                    <div class="splash">
                        <div class="login-logo"><span class="x-mark">"X"</span></div>
                        <p>"Xgit"</p>
                    </div>
                }.into_any(),
                AuthState::LoggedOut => view! { <LoginPage auth=auth /> }.into_any(),
                AuthState::LoggedIn(user) => view! {
                    <div class="main-layout">
                        <div class="content">
                            {move || match tab.get() {
                                Tab::Home => view! { <HomePage /> }.into_any(),
                                Tab::Activity => view! { <ActivityPage /> }.into_any(),
                                Tab::Favorites => view! { <FavoritesPage /> }.into_any(),
                                Tab::Profile => view! { <ProfilePage user=user.clone() auth=auth tab=tab /> }.into_any(),
                            }}
                        </div>
                        <nav class="tab-bar">
                            <button class=move || if tab.get() == Tab::Home { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Home)>
                                <span class="tab-icon">{icon_home()}</span><span>"首页"</span><i class="tab-dot"></i>
                            </button>
                            <button class=move || if tab.get() == Tab::Activity { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Activity)>
                                <span class="tab-icon">{icon_activity()}</span><span>"动态"</span><i class="tab-dot"></i>
                            </button>
                            <button class=move || if tab.get() == Tab::Favorites { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Favorites)>
                                <span class="tab-icon">{icon_bookmark()}</span><span>"收藏"</span><i class="tab-dot"></i>
                            </button>
                            <button class=move || if tab.get() == Tab::Profile { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Profile)>
                                <span class="tab-icon">{icon_profile()}</span><span>"我的"</span><i class="tab-dot"></i>
                            </button>
                        </nav>
                    </div>
                }.into_any(),
            }}
        </main>
    }
}

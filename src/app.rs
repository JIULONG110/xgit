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

#[component]
fn RepoCard(
    repo: TrendingRepo,
    starred_set: RwSignal<Vec<String>>,
    period_label: &'static str,
    top: bool,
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
        move |_| {
            let now_starred = starred_set.get().contains(&full_name);
            let full_name = full_name.clone();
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
    };
    let open_repo = {
        let url = format!("https://github.com/{full_name}");
        move |_| {
            let url = url.clone();
            spawn_local(async move {
                let _ = invoke::<serde_json::Value>(
                    "plugin:opener|open_url",
                    serde_json::json!({ "url": url }),
                )
                .await;
            });
        }
    };
    view! {
        <article class="repo-card" on:click=open_repo>
            {top.then(|| view! { <span class="top-ribbon">"今日第一"</span> })}
            <div class="repo-main">
                <div class="repo-head">
                    <img class="repo-avatar-img" src=avatar_url alt="" />
                    <span class="repo-name">{owner} " / " {name}</span>
                    <span class="repo-public">"· Public"</span>
                    <button class=move || if is_starred() { "star-btn starred" } else { "star-btn" } on:click=toggle>
                        {move || if is_starred_text() { "★ 已 Star" } else { "☆ Star" }}
                    </button>
                </div>
                <p class="repo-desc">{repo.description.clone()}</p>
                <div class="repo-stats">
                    <span>"★ " {fmt_count(repo.stars)}</span>
                    <span>"⑂ " {fmt_count(repo.forks)}</span>
                    {(!lang.is_empty()).then(|| view! {
                        <span class="lang"><i style=format!("background:{lang_color}")></i>{lang.clone()}</span>
                    })}
                    {(repo.stars_period > 0).then(|| view! {
                        <span class="today">"▲ " {fmt_full(repo.stars_period)} " " {period_label}</span>
                    })}
                </div>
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
    let periods = ["今日", "本周", "本月"];
    let period_keys = ["daily", "weekly", "monthly"];
    let period_labels = ["今日新增", "本周新增", "本月新增"];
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
    // 首次加载 + 已 Star 集合
    load();
    spawn_local(async move {
        if let Ok(starred) = invoke::<Vec<TrendingRepo>>("fetch_starred", serde_json::json!({})).await {
            starred_set.set(starred.iter().map(|r| r.full_name.clone()).collect());
        }
    });

    view! {
        <section class="page">
            <header class="home-header">
                <div>
                    <h1 class="wordmark"><span class="x-mark">"X"</span>"git"</h1>
                    <p class="subtitle">"每日热门 · 发现优质开源"</p>
                </div>
                <button class="icon-btn" aria-label="刷新" on:click=move |_| load()>"↻"</button>
            </header>
            <div class="overview-strip">
                <span class="flame">"🔥"</span>
                {move || {
                    let list = repos.get();
                    let total: u64 = list.iter().map(|r| r.stars_period).sum();
                    view! {
                        <span>{periods[period.get()]} " " <b>{list.len()}</b> " 个热门仓库 · 新增星标 " <b>{fmt_count(total)}</b></span>
                    }
                }}
                <span class="overview-arrow">"↗"</span>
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
                {move || repos.get().into_iter().enumerate().map(|(i, r)| view! {
                    <RepoCard repo=r starred_set=starred_set period_label=period_labels[period.get()] top={i == 0 && period.get() == 0} />
                }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn ActivityPage() -> impl IntoView {
    let items = RwSignal::new(Vec::<ActivityItem>::new());
    let loading = RwSignal::new(true);
    let error = RwSignal::new(None::<String>);
    spawn_local(async move {
        match invoke::<Vec<ActivityItem>>("fetch_activity", serde_json::json!({})).await {
            Ok(list) => items.set(list),
            Err(e) => error.set(Some(e)),
        }
        loading.set(false);
    });
    view! {
        <section class="page">
            <h1 class="page-title">"动态"</h1>
            {move || loading.get().then(|| view! { <p class="loading-note">"正在拉取关注动态…"</p> })}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            {move || (!loading.get() && items.get().is_empty() && error.get().is_none()).then(|| view! {
                <p class="loading-note">"暂无动态，关注一些开发者后这里会有更新"</p>
            })}
            <div class="activity-list">
                {move || items.get().into_iter().map(|a| view! {
                    <article class="activity-card">
                        <div class="activity-head">
                            <img class="repo-avatar-img" src=a.actor_avatar.clone() alt="" />
                            <span class="activity-actor">{a.actor.clone()}</span>
                            <span class="activity-action">{a.action.clone()}</span>
                            <span class="activity-time">{a.time_text.clone()}</span>
                        </div>
                        <div class="activity-repo">{a.repo.clone()}{(!a.note.is_empty()).then(|| view! { <span class="activity-note-inline">" · " {a.note.clone()}</span> })}</div>
                    </article>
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
            <h1 class="page-title">"收藏" <span class="count-badge">{move || repos.get().len()}</span></h1>
            {move || loading.get().then(|| view! { <p class="loading-note">"正在拉取我的 Star…"</p> })}
            {move || error.get().map(|e| view! { <p class="login-error">{e}</p> })}
            {move || (!loading.get() && repos.get().is_empty() && error.get().is_none()).then(|| view! {
                <p class="loading-note">"还没有 Star 过仓库，去首页点 Star 吧"</p>
            })}
            <div class="repo-list">
                {move || repos.get().into_iter().map(|r| view! {
                    <RepoCard repo=r starred_set=starred_set period_label="" top=false />
                }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn ProfilePage(user: UserInfo, auth: RwSignal<AuthState>) -> impl IntoView {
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
            <h1 class="page-title">"我的"</h1>
            <div class="profile-card">
                <div class="profile-head">
                    <span class="profile-avatar"><span class="x-mark">"X"</span></span>
                    <div>
                        <div class="profile-name">{user.login.clone()}</div>
                        <div class="profile-sub">{display_name} " · GitHub 已登录"</div>
                    </div>
                </div>
                <div class="profile-stats">
                    <div><b>{move || star_count.get().map(|n| n.to_string()).unwrap_or_else(|| "–".to_string())}</b><span>"Star 过"</span></div>
                </div>
            </div>
            <nav class="menu-list">
                <button class="menu-item"><span>"我的收藏"</span><span class="menu-count">{move || star_count.get().map(|n| format!("{n} ›")).unwrap_or_else(|| "›".to_string())}</span></button>
                <button class="menu-item"><span>"历史榜单"</span><span>"›"</span></button>
                <button class="menu-item"><span>"关注动态"</span><span>"›"</span></button>
                <button class="menu-item"><span>"设置"</span><span>"›"</span></button>
            </nav>
            <button class="logout-btn" on:click=logout>"退出登录"</button>
            <p class="version">"Xgit v0.2.0 · 阶段 2"</p>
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
                                Tab::Profile => view! { <ProfilePage user=user.clone() auth=auth /> }.into_any(),
                            }}
                        </div>
                        <nav class="tab-bar">
                            <button class=move || if tab.get() == Tab::Home { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Home)>
                                <span class="tab-icon">"⌂"</span><span>"首页"</span>
                            </button>
                            <button class=move || if tab.get() == Tab::Activity { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Activity)>
                                <span class="tab-icon">"◉"</span><span>"动态"</span>
                            </button>
                            <button class=move || if tab.get() == Tab::Favorites { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Favorites)>
                                <span class="tab-icon">"🔖"</span><span>"收藏"</span>
                            </button>
                            <button class=move || if tab.get() == Tab::Profile { "tab active" } else { "tab" } on:click=move |_| tab.set(Tab::Profile)>
                                <span class="tab-icon">"👤"</span><span>"我的"</span>
                            </button>
                        </nav>
                    </div>
                }.into_any(),
            }}
        </main>
    }
}

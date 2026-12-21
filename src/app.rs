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

// ---------- 示例数据（阶段 2 换真实抓取） ----------
// TODO(阶段2): 首页数据改为 Rust 核心解析 github.com/trending 后经命令下发。

struct Repo {
    owner: &'static str,
    name: &'static str,
    desc: &'static str,
    lang: &'static str,
    lang_color: &'static str,
    stars: &'static str,
    forks: &'static str,
    today: &'static str,
    comments: u32,
    tags: &'static [&'static str],
    trend: &'static [f64],
    trend_color: &'static str,
    top: bool,
}

const SAMPLE_REPOS: &[Repo] = &[
    Repo {
        owner: "tauri-apps",
        name: "tauri",
        desc: "用 Rust 构建更小、更快、更安全的跨平台桌面与移动应用。",
        lang: "Rust",
        lang_color: "#dea584",
        stars: "68.2k",
        forks: "3.1k",
        today: "+1,842",
        comments: 128,
        tags: &["rust", "desktop", "cross-platform"],
        trend: &[1.0, 1.4, 1.2, 2.2, 3.4, 4.8, 6.5, 8.0],
        trend_color: "#f5c542",
        top: true,
    },
    Repo {
        owner: "ollama",
        name: "ollama",
        desc: "在本地一键运行 Llama、Mistral、Gemma 等大语言模型，简单高效。",
        lang: "Go",
        lang_color: "#00add8",
        stars: "102.7k",
        forks: "8.4k",
        today: "+1,536",
        comments: 96,
        tags: &["ai", "llm", "local-llm"],
        trend: &[1.0, 1.3, 1.6, 1.9, 2.4, 3.0, 3.8, 4.6],
        trend_color: "#2ee6a8",
        top: false,
    },
    Repo {
        owner: "shadcn-ui",
        name: "ui",
        desc: "优雅可复用的 React 组件库，基于 Radix UI 与 Tailwind CSS。",
        lang: "TypeScript",
        lang_color: "#3178c6",
        stars: "76.3k",
        forks: "5.4k",
        today: "+1,204",
        comments: 84,
        tags: &["react", "ui", "tailwindcss"],
        trend: &[4.0, 3.2, 2.1, 1.4, 2.0, 3.4, 5.2, 6.8],
        trend_color: "#5aa2ff",
        top: false,
    },
    Repo {
        owner: "langchain-ai",
        name: "langchain",
        desc: "构建由大语言模型驱动的应用框架，连接数据、工具与智能体。",
        lang: "Python",
        lang_color: "#3572a5",
        stars: "92.8k",
        forks: "14.7k",
        today: "+987",
        comments: 73,
        tags: &["ai", "llm", "framework", "agent"],
        trend: &[3.0, 3.4, 3.1, 3.8, 4.2, 4.6, 5.0, 5.4],
        trend_color: "#2ee6a8",
        top: false,
    },
    Repo {
        owner: "supabase",
        name: "supabase",
        desc: "开源的 Firebase 替代方案，提供数据库、认证、存储与实时 API。",
        lang: "TypeScript",
        lang_color: "#3178c6",
        stars: "71.8k",
        forks: "7.2k",
        today: "+876",
        comments: 81,
        tags: &["database", "postgres", "backend"],
        trend: &[2.0, 4.6, 5.2, 5.0, 5.4, 5.2, 5.6, 5.8],
        trend_color: "#a78bfa",
        top: false,
    },
];

struct ActivityItem {
    actor: &'static str,
    action: &'static str,
    repo: &'static str,
    note: &'static str,
    time: &'static str,
}

const SAMPLE_ACTIVITY: &[ActivityItem] = &[
    ActivityItem {
        actor: "vercel",
        action: "发布了新版本",
        repo: "vercel / next.js · v15.2.0",
        note: "性能与 Turbopack 稳定性更新。",
        time: "2 小时前",
    },
    ActivityItem {
        actor: "shadcn",
        action: "Star 了",
        repo: "radix-ui / primitives",
        note: "无障碍 UI 组件基元库。",
        time: "5 小时前",
    },
    ActivityItem {
        actor: "astral-sh",
        action: "发布了新版本",
        repo: "astral-sh / uv · 0.5.0",
        note: "Python 包管理再提速。",
        time: "昨天",
    },
];

// ---------- 小组件 ----------

fn sparkline(points: &'static [f64], color: &'static str) -> impl IntoView {
    let max = points.iter().cloned().fold(0.0_f64, f64::max);
    let min = points.iter().cloned().fold(f64::MAX, f64::min);
    let range = if max - min < f64::EPSILON { 1.0 } else { max - min };
    let w = 72.0;
    let h = 28.0;
    let step = w / (points.len() - 1) as f64;
    let coords: Vec<String> = points
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = i as f64 * step;
            let y = h - 2.0 - (v - min) / range * (h - 4.0);
            format!("{x:.1},{y:.1}")
        })
        .collect();
    let line = coords.join(" ");
    let area = format!("0,{h} {} {w},{h}", coords.join(" "));
    view! {
        <svg class="spark" viewBox="0 0 72 28" preserveAspectRatio="none">
            <polygon points=area fill=color opacity="0.16" />
            <polyline points=line fill="none" stroke=color stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round" />
        </svg>
    }
}

#[component]
fn RepoCard(repo: &'static Repo, starred: RwSignal<Vec<bool>>, index: usize) -> impl IntoView {
    let is_starred = move || starred.get().get(index).copied().unwrap_or(false);
    let toggle = move |_| {
        starred.update(|v| {
            if let Some(slot) = v.get_mut(index) {
                *slot = !*slot;
            }
        });
    };
    let initial = repo.owner.chars().next().unwrap_or('?').to_uppercase().to_string();
    view! {
        <article class="repo-card">
            {repo.top.then(|| view! { <span class="top-ribbon">"今日第一"</span> })}
            <div class="repo-main">
                <div class="repo-head">
                    <span class="repo-avatar">{initial}</span>
                    <span class="repo-name">{repo.owner} " / " {repo.name}</span>
                    <span class="repo-public">"· Public"</span>
                    <button class=move || if is_starred() { "star-btn starred" } else { "star-btn" } on:click=toggle>
                        {move || if is_starred() { "★ 已 Star" } else { "☆ Star" }}
                    </button>
                </div>
                <p class="repo-desc">{repo.desc}</p>
                <div class="repo-tags">
                    {repo.tags.iter().map(|t| view! { <span class="tag">{*t}</span> }).collect::<Vec<_>>()}
                </div>
                <div class="repo-stats">
                    <span>"★ " {repo.stars}</span>
                    <span>"⑂ " {repo.forks}</span>
                    <span class="lang"><i style=format!("background:{}", repo.lang_color)></i>{repo.lang}</span>
                    <span class="today">"▲ " {repo.today} " 今日新增"</span>
                    <span class="comment-count">"💬 " {repo.comments}</span>
                </div>
            </div>
            <div class="repo-trend">{sparkline(repo.trend, repo.trend_color)}</div>
        </article>
    }
}

// ---------- 页面 ----------

#[component]
fn HomePage() -> impl IntoView {
    let period = RwSignal::new(0usize);
    let lang = RwSignal::new(0usize);
    let starred = RwSignal::new(vec![false; SAMPLE_REPOS.len()]);
    let periods = ["今日", "本周", "本月"];
    let langs = ["+ 全部", "TypeScript", "Python", "Go", "Rust", "Swift", "Kotlin"];
    view! {
        <section class="page">
            <header class="home-header">
                <div>
                    <h1 class="wordmark"><span class="x-mark">"X"</span>"git"</h1>
                    <p class="subtitle">"每日热门 · 发现优质开源"</p>
                </div>
                <button class="icon-btn" aria-label="搜索">"⌕"</button>
            </header>
            <div class="overview-strip">
                <span class="flame">"🔥"</span>
                <span>"今日 " <b>"25"</b> " 个热门仓库 · 新增星标 " <b>"18.2k"</b></span>
                <span class="overview-arrow">"↗"</span>
            </div>
            <div class="segmented">
                {periods.iter().enumerate().map(|(i, p)| view! {
                    <button
                        class=move || if period.get() == i { "seg active" } else { "seg" }
                        on:click=move |_| period.set(i)
                    >{*p}</button>
                }).collect::<Vec<_>>()}
            </div>
            <div class="chip-row">
                {langs.iter().enumerate().map(|(i, l)| view! {
                    <button
                        class=move || if lang.get() == i { "chip active" } else { "chip" }
                        on:click=move |_| lang.set(i)
                    >{*l}</button>
                }).collect::<Vec<_>>()}
            </div>
            <p class="sample-note">"示例数据 · 阶段 2 接入真实 Trending"</p>
            <div class="repo-list">
                {SAMPLE_REPOS.iter().enumerate().map(|(i, r)| view! {
                    <RepoCard repo=r starred=starred index=i />
                }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn ActivityPage() -> impl IntoView {
    view! {
        <section class="page">
            <h1 class="page-title">"动态"</h1>
            <div class="chip-row">
                <button class="chip active">"全部"</button>
                <button class="chip">"发版"</button>
                <button class="chip">"关注"</button>
            </div>
            <p class="sample-note">"示例数据 · 阶段 4 接入关注动态"</p>
            <div class="activity-list">
                {SAMPLE_ACTIVITY.iter().map(|a| view! {
                    <article class="activity-card">
                        <div class="activity-head">
                            <span class="repo-avatar">{a.actor.chars().next().unwrap_or('?').to_uppercase().to_string()}</span>
                            <span class="activity-actor">{a.actor}</span>
                            <span class="activity-action">{a.action}</span>
                            <span class="activity-time">{a.time}</span>
                        </div>
                        <div class="activity-repo">{a.repo}</div>
                        <p class="activity-note">{a.note}</p>
                    </article>
                }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn FavoritesPage() -> impl IntoView {
    let starred = RwSignal::new(vec![true; SAMPLE_REPOS.len()]);
    view! {
        <section class="page">
            <h1 class="page-title">"收藏" <span class="count-badge">"5"</span></h1>
            <div class="search-field">"搜索收藏的仓库…"</div>
            <p class="sample-note">"示例数据 · 阶段 5 接入本地收藏"</p>
            <div class="repo-list">
                {SAMPLE_REPOS.iter().enumerate().map(|(i, r)| view! {
                    <RepoCard repo=r starred=starred index=i />
                }).collect::<Vec<_>>()}
            </div>
        </section>
    }
}

#[component]
fn ProfilePage(user: UserInfo, auth: RwSignal<AuthState>) -> impl IntoView {
    let display_name = user.name.clone().unwrap_or_else(|| user.login.clone());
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
                    <div><b>"12"</b><span>"收藏"</span></div>
                    <div><b>"48"</b><span>"Star 过"</span></div>
                    <div><b>"5"</b><span>"评论"</span></div>
                </div>
            </div>
            <nav class="menu-list">
                <button class="menu-item"><span>"我的收藏"</span><span class="menu-count">"12 ›"</span></button>
                <button class="menu-item"><span>"历史榜单"</span><span>"›"</span></button>
                <button class="menu-item"><span>"关注动态"</span><span>"›"</span></button>
                <button class="menu-item"><span>"设置"</span><span>"›"</span></button>
            </nav>
            <button class="logout-btn" on:click=logout>"退出登录"</button>
            <p class="version">"Xgit v0.1.0 · 阶段 1"</p>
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

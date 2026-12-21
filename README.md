# Xgit

纯 GitHub 每日热门刷流 App（安卓）。Tauri 2 + Leptos，全 Rust，GitHub Actions 出 APK。

## 当前状态：阶段 1（脚手架 + GitHub 登录）

- GitHub OAuth 设备码登录（`src-tauri/src/lib.rs`），令牌持久化，启动直达首页
- 四标签外壳：首页 / 动态 / 收藏 / 我的（首页为示例数据，阶段 2 接真实 Trending）
- 退出登录清令牌回登录页

## 待办前置

1. 在 GitHub 注册 OAuth App（开启 Device Flow），把 Client ID 填入 `src-tauri/src/lib.rs` 的 `CLIENT_ID` 常量。
2. 推送到 GitHub 后，`.github/workflows/android.yml` 自动构建 arm64 debug APK。

## 本地开发

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo tauri dev        # 桌面预览（需系统 WebView 依赖）
trunk serve            # 仅前端预览 http://localhost:1420
```

## 验证

```bash
cargo check --target wasm32-unknown-unknown
trunk build
```

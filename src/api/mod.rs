// HTTP API handler 子模块。
//
// 从 `src/main.rs` 按域拆出：每个模块负责一组路由的请求/响应类型与处理函数。
// 共享的 `AppState`、辅助函数与宏仍在 crate 根（`crate::AppState` 等）。

pub mod actions;
pub mod asr;
pub mod assets;
pub mod branches;
pub mod chat;
pub mod config;
pub mod flows;
pub mod fs;
pub mod instructions;
pub mod lua_tools;
pub mod misc;
pub mod packs;
pub mod plugins;
pub mod scenes;
pub mod sessions;
pub mod sops;
pub mod tools;
pub mod ws;

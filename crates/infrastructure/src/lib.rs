//! 인프라 계층 — 도메인 포트의 구현(어댑터). 외부 세계(HTTP·RSS·구글 챗·Claude)는 여기에만 있다.

mod claude;
mod console;
mod google_chat;
mod medium;

use std::time::Duration;

pub use claude::ClaudeSummarizer;
pub use console::ConsoleNotifier;
pub use google_chat::GoogleChatWebhook;
pub use medium::{MediumBodies, MediumFeed};

/// 모든 어댑터가 공유하는 HTTP 클라이언트 (타임아웃·User-Agent 를 한 곳에서 설정).
pub fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("Mozilla/5.0 (compatible; medium-digest/0.1; feed-reader)")
        .build()
        .into()
}

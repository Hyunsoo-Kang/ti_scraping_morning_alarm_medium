//! 조립 루트 — 설정을 읽고 어댑터를 유스케이스에 꽂아 한 번 실행한다.

use std::env;

use anyhow::{Context, Result, ensure};
use application::DailyDigest;
use chrono::{Duration, Utc};
use domain::{ArticleSource, Notifier, Summarizer};
use infrastructure::{ClaudeSummarizer, ConsoleNotifier, GoogleChatWebhook, MediumBodies, MediumFeed, http_agent};

fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let dry_run = env::args().any(|arg| arg == "--dry-run");
    let agent = http_agent();

    let sources: Vec<Box<dyn ArticleSource>> = env::var("MEDIUM_FEEDS")
        .context("MEDIUM_FEEDS 가 없습니다 (.env.example 참고)")?
        .split(',')
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| Box::new(MediumFeed { agent: agent.clone(), path: path.to_string() }) as Box<dyn ArticleSource>)
        .collect();
    ensure!(!sources.is_empty(), "MEDIUM_FEEDS 가 비어 있습니다");

    let bodies = Box::new(MediumBodies { agent: agent.clone() });

    let notifier: Box<dyn Notifier> = if dry_run {
        Box::new(ConsoleNotifier)
    } else {
        Box::new(GoogleChatWebhook {
            agent,
            url: env::var("GOOGLE_CHAT_WEBHOOK_URL")
                .context("GOOGLE_CHAT_WEBHOOK_URL 이 없습니다 (.env.example 참고, 미리보기는 --dry-run)")?,
        })
    };

    // 자격 증명이 없으면 요약 없이(원문 제목·소개만) 보낸다.
    let summarizer = match ClaudeSummarizer::from_env(
        env::var("ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-opus-5-5".to_string()),
    ) {
        Ok(summarizer) => Some(Box::new(summarizer) as Box<dyn Summarizer>),
        Err(e) => {
            eprintln!("한글 요약 끔 — Claude 자격 증명 없음: {e:#}");
            None
        }
    };

    let digest = DailyDigest {
        sources,
        summarizer,
        bodies,
        notifier,
        lookback: Duration::hours(match env::var("LOOKBACK_HOURS") {
            Ok(hours) => hours.parse().context("LOOKBACK_HOURS 는 숫자여야 합니다")?,
            Err(_) => 24,
        }),
        max_articles: match env::var("MAX_ARTICLES") {
            Ok(max) => max.parse().context("MAX_ARTICLES 는 숫자여야 합니다")?,
            Err(_) => 10,
        },
    };

    let sent = digest.run(Utc::now())?;
    println!("{} 새 글 {sent}건{}", Utc::now().format("%F %T UTC"), if dry_run { " (dry-run)" } else { " 전송" });
    Ok(())
}

//! 도메인 계층 — 엔티티와 포트(트레이트)만 둔다. HTTP·RSS·구글 챗·AI 를 모른다.

use anyhow::Result;
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq)]
pub struct Article {
    /// 피드가 달라도 같은 글이면 같은 값 (Medium guid).
    pub id: String,
    pub title: String,
    pub url: String,
    pub author: String,
    pub published_at: DateTime<Utc>,
    /// 피드가 주는 소개 한 줄 (본문 아님).
    pub excerpt: String,
    pub tags: Vec<String>,
    /// 본문 텍스트 — `BodySource` 가 채운다. 공개되지 않은 글(멤버 전용 등)은 None.
    pub body: Option<String>,
}

/// 글의 한글 정리 — 알림 쪽이 모양을 잡을 수 있게 조각으로 나눠 둔다.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub title: String,
    /// 글의 요지 (본문이 없으면 무엇을 다루는 글인지 소개).
    pub gist: String,
    /// 핵심 내용 — 본문을 읽지 못했으면 비어 있다.
    pub points: Vec<String>,
    /// 결론·시사점.
    pub takeaway: Option<String>,
}

/// 다이제스트 한 줄 — 요약에 실패했거나 요약기를 안 쓰면 `summary` 는 None.
#[derive(Debug, Clone, PartialEq)]
pub struct DigestItem {
    pub article: Article,
    pub summary: Option<Summary>,
}

/// 글을 가져오는 곳 (구현: infrastructure).
pub trait ArticleSource {
    fn name(&self) -> &str;
    fn fetch(&self) -> Result<Vec<Article>>;
}

/// 글 본문을 가져오는 곳. 본문이 공개되지 않았으면 Ok(None).
pub trait BodySource {
    fn body(&self, article: &Article) -> Result<Option<String>>;
}

/// 글 하나를 한글로 요약하는 곳 (본문이 있으면 본문 기준, 없으면 제목·소개 기준).
pub trait Summarizer {
    fn summarize(&self, article: &Article) -> Result<Summary>;
}

/// 다이제스트를 알리는 곳 (구현: infrastructure).
pub trait Notifier {
    fn notify(&self, items: &[DigestItem]) -> Result<()>;
}

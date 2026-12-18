//! 애플리케이션 계층 — 유스케이스. 도메인 포트에만 의존한다.

use std::collections::HashSet;

use anyhow::{Result, bail};
use chrono::{DateTime, Duration, Utc};
use domain::{ArticleSource, BodySource, DigestItem, Notifier, Summarizer};

pub struct DailyDigest {
    pub sources: Vec<Box<dyn ArticleSource>>,
    /// None 이면 요약 없이 원문 제목·소개만 보낸다.
    pub summarizer: Option<Box<dyn Summarizer>>,
    /// 요약에 쓸 본문을 가져오는 곳 (요약기가 있을 때만 호출).
    pub bodies: Box<dyn BodySource>,
    pub notifier: Box<dyn Notifier>,
    pub lookback: Duration,
    pub max_articles: usize,
}

impl DailyDigest {
    /// 수집 → 기간 필터 → 중복 제거 → 최신순 정렬 → 본문·요약 → 알림. 보낸 글 수를 돌려준다.
    pub fn run(&self, now: DateTime<Utc>) -> Result<usize> {
        let since = now - self.lookback;
        let mut seen = HashSet::new();
        let mut articles = Vec::new();
        let mut failures = Vec::new();

        for source in &self.sources {
            match source.fetch() {
                Ok(fetched) => articles.extend(
                    fetched
                        .into_iter()
                        .filter(|a| a.published_at >= since && seen.insert(a.id.clone())),
                ),
                Err(e) => failures.push(format!("{}: {e:#}", source.name())),
            }
        }

        // 일부 피드만 실패하면 나머지로 계속 보내고, 전부 실패했을 때만 오류로 끝낸다.
        if !failures.is_empty() && failures.len() == self.sources.len() {
            bail!("모든 피드 수집 실패 — {}", failures.join(" / "));
        }
        for failure in &failures {
            eprintln!("피드 수집 실패(건너뜀) — {failure}");
        }

        articles.sort_by(|a, b| b.published_at.cmp(&a.published_at));
        articles.truncate(self.max_articles);
        if articles.is_empty() {
            return Ok(0);
        }

        // 본문·요약은 글마다 따로 시도한다 — 하나가 실패해도 그 글만 요약 없이 보낸다.
        let items: Vec<DigestItem> = articles
            .into_iter()
            .map(|mut article| {
                let summary = self.summarizer.as_ref().and_then(|summarizer| {
                    article.body = self.bodies.body(&article).unwrap_or_else(|e| {
                        eprintln!("본문 수집 실패(소개만으로 요약) — {}: {e:#}", article.title);
                        None
                    });
                    summarizer
                        .summarize(&article)
                        .map_err(|e| eprintln!("요약 실패(요약 없이 전송) — {}: {e:#}", article.title))
                        .ok()
                });
                DigestItem { article, summary }
            })
            .collect();
        self.notifier.notify(&items)?;
        Ok(items.len())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use anyhow::anyhow;
    use chrono::TimeZone;
    use domain::{Article, Summary};

    use super::*;

    struct FakeSource(Result<Vec<Article>, String>);
    impl ArticleSource for FakeSource {
        fn name(&self) -> &str {
            "fake"
        }
        fn fetch(&self) -> Result<Vec<Article>> {
            self.0.clone().map_err(|e| anyhow!(e))
        }
    }

    struct FakeBodies;
    impl BodySource for FakeBodies {
        fn body(&self, article: &Article) -> Result<Option<String>> {
            Ok(Some(format!("body of {}", article.id)))
        }
    }

    /// true 면 본문 유무를 담은 요약을 돌려주고, false 면 실패한다.
    struct FakeSummarizer(bool);
    impl Summarizer for FakeSummarizer {
        fn summarize(&self, article: &Article) -> Result<Summary> {
            if !self.0 {
                bail!("api down");
            }
            Ok(Summary {
                title: format!("ko:{}:{}", article.id, article.body.is_some()),
                gist: String::new(),
                points: Vec::new(),
                takeaway: None,
            })
        }
    }

    struct RecordingNotifier(Arc<Mutex<Vec<String>>>);
    impl Notifier for RecordingNotifier {
        fn notify(&self, items: &[DigestItem]) -> Result<()> {
            self.0.lock().unwrap().extend(items.iter().map(|item| match &item.summary {
                Some(summary) => summary.title.clone(),
                None => item.article.id.clone(),
            }));
            Ok(())
        }
    }

    #[test]
    fn filters_dedupes_sorts_summarizes_and_survives_failures() {
        let now = Utc.with_ymd_and_hms(2026, 12, 18, 0, 0, 0).unwrap();
        let article = |id: &str, hours_ago: i64| Article {
            id: id.into(),
            title: id.into(),
            url: format!("https://medium.com/p/{id}"),
            author: "author".into(),
            published_at: now - Duration::hours(hours_ago),
            excerpt: String::new(),
            tags: Vec::new(),
            body: None,
        };

        // (요약기, 기대 결과) — 요약 성공 / 요약 실패 / 요약기 없음.
        for (summarizer, expected) in [
            (Some(true), ["ko:a:true", "ko:b:true"]),
            (Some(false), ["a", "b"]),
            (None, ["a", "b"]),
        ] {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let digest = DailyDigest {
                sources: vec![
                    Box::new(FakeSource(Ok(vec![article("old", 30), article("b", 5)]))),
                    Box::new(FakeSource(Err("503".into()))),
                    Box::new(FakeSource(Ok(vec![article("b", 5), article("a", 1), article("c", 9)]))),
                ],
                summarizer: summarizer.map(|ok| Box::new(FakeSummarizer(ok)) as Box<dyn Summarizer>),
                bodies: Box::new(FakeBodies),
                notifier: Box::new(RecordingNotifier(sent.clone())),
                lookback: Duration::hours(24),
                max_articles: 2,
            };

            assert_eq!(digest.run(now).unwrap(), 2);
            assert_eq!(*sent.lock().unwrap(), expected);
        }
    }
}

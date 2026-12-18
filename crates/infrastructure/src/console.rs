use anyhow::Result;
use domain::{DigestItem, Notifier};

/// `--dry-run` 용 — 보내지 않고 표준 출력에 찍는다.
pub struct ConsoleNotifier;

impl Notifier for ConsoleNotifier {
    fn notify(&self, items: &[DigestItem]) -> Result<()> {
        for item in items {
            let article = &item.article;
            let (title, body) = match &item.summary {
                Some(summary) => (
                    summary.title.as_str(),
                    format!(
                        "{}{}{}",
                        summary.gist,
                        summary.points.iter().map(|point| format!("\n  • {point}")).collect::<String>(),
                        summary.takeaway.iter().map(|takeaway| format!("\n  → {takeaway}")).collect::<String>(),
                    ),
                ),
                None => (article.title.as_str(), article.excerpt.clone()),
            };
            println!(
                "■ {title}  [본문 {}]\n{body}\n  {} · {} · {}\n  {}\n",
                article.body.as_ref().map_or("없음".to_string(), |b| format!("{}자", b.chars().count())),
                article.title,
                article.author,
                article.published_at.format("%m-%d %H:%M UTC"),
                article.url
            );
        }
        Ok(())
    }
}

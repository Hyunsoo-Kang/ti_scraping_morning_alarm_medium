use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use domain::{Article, ArticleSource, BodySource};

/// RSS 주소 하나를 받아 파싱한다 — 글 목록·본문 수집이 함께 쓴다.
fn read_channel(agent: &ureq::Agent, url: &str) -> Result<rss::Channel> {
    let body = agent
        .get(url)
        .call()
        .with_context(|| format!("GET {url}"))?
        .body_mut()
        .read_to_vec()?;
    rss::Channel::read_from(&body[..]).with_context(|| format!("RSS 파싱 {url}"))
}

/// `https://medium.com/feed/{path}` RSS 피드 하나. path 예: `tag/rust`, `@username`, `better-programming`.
pub struct MediumFeed {
    pub agent: ureq::Agent,
    pub path: String,
}

impl ArticleSource for MediumFeed {
    fn name(&self) -> &str {
        &self.path
    }

    fn fetch(&self) -> Result<Vec<Article>> {
        let channel = read_channel(&self.agent, &format!("https://medium.com/feed/{}", self.path))?;

        // 링크·제목·발행일이 없는 항목은 건너뛴다 (`?` → None).
        Ok(channel
            .items()
            .iter()
            .filter_map(|item| {
                let link = item.link()?;
                // `?source=rss-...` 추적 파라미터 제거.
                let url = link.split('?').next().unwrap_or(link).to_string();
                Some(Article {
                    id: item.guid().map_or_else(|| url.clone(), |g| g.value().to_string()),
                    title: item.title()?.trim().to_string(),
                    author: item
                        .dublin_core_ext()
                        .and_then(|dc| dc.creators().first().cloned())
                        .unwrap_or_default(),
                    published_at: DateTime::parse_from_rfc2822(item.pub_date()?)
                        .ok()?
                        .with_timezone(&Utc),
                    // description 은 HTML 조각 — 소개 문단(medium-feed-snippet)만 꺼낸다.
                    excerpt: item
                        .description()
                        .and_then(|html| html.split_once("medium-feed-snippet\">"))
                        .and_then(|(_, rest)| rest.split_once("</p>"))
                        .map(|(snippet, _)| snippet.trim().to_string())
                        .unwrap_or_default(),
                    tags: item.categories().iter().map(|c| c.name().to_string()).collect(),
                    body: None,
                    url,
                })
            })
            .collect())
    }
}

/// 글 본문을 그 글의 작가·퍼블리케이션 RSS 피드에서 찾는다.
/// 태그 피드에는 본문이 없지만 작가 피드에는 공개 글의 본문(`content:encoded`)이 실린다.
pub struct MediumBodies {
    pub agent: ureq::Agent,
}

impl BodySource for MediumBodies {
    fn body(&self, article: &Article) -> Result<Option<String>> {
        // 글 주소에서 마지막 조각(슬러그)을 떼면 작가·퍼블리케이션 주소가 된다.
        //   https://medium.com/@user/slug → https://medium.com/feed/@user
        //   https://user.medium.com/slug  → https://user.medium.com/feed
        let (base, _) = article.url.rsplit_once('/').context("글 주소 형식이 예상과 다름")?;
        let feed_url = match base.strip_prefix("https://medium.com") {
            Some(path) => format!("https://medium.com/feed{path}"),
            None => format!("{base}/feed"),
        };
        let channel = read_channel(&self.agent, &feed_url)?;

        let Some(html) = channel
            .items()
            .iter()
            .find(|item| item.guid().map(|g| g.value()) == Some(article.id.as_str()))
            .and_then(|item| item.content())
        else {
            return Ok(None);
        };

        // 태그를 걷어내 텍스트만 남긴다 (본문의 `<` `>` 는 엔티티로 들어 있어 안전).
        let mut text = String::with_capacity(html.len());
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => {
                    in_tag = true;
                    text.push(' ');
                }
                '>' => in_tag = false,
                _ if !in_tag => text.push(c),
                _ => {}
            }
        }
        Ok(Some(text))
    }
}

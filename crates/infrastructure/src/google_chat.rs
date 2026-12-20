use std::{thread, time::Duration};

use anyhow::{Context, Result};
use chrono::FixedOffset;
use domain::{Article, DigestItem, Notifier};
use serde_json::{Value, json};

/// 메시지 크기 상한 — 구글 챗 한도 32,000바이트보다 조금 낮게 잡는다.
const MAX_MESSAGE_BYTES: usize = 30_000;
/// 접지 않고 바로 보여 주는 핵심 항목 수 — 나머지는 "더보기" 뒤로 접는다.
const VISIBLE_POINTS: usize = 2;
/// 429 를 받았을 때 다시 보내 보는 횟수 (2초부터 두 배씩 기다린다).
const RATE_LIMIT_RETRIES: u32 = 5;

/// 주제별 강조색: (Medium 태그, 표시 이름, RGB). 글의 태그와 처음 맞는 것을 쓴다.
const TOPICS: [(&str, &str, [u8; 3]); 3] = [
    ("react", "React", [0x1a, 0x73, 0xe8]),
    ("data-science", "Data Science", [0x93, 0x34, 0xe6]),
    ("software-engineering", "Software Engineering", [0x18, 0x80, 0x38]),
];
const OTHER_TOPIC: (&str, [u8; 3]) = ("기타", [0xc2, 0x57, 0x0c]);

/// 구글 챗 스페이스의 수신 웹훅 — 다이제스트 전체를 메시지 하나로 보내고, 글 하나가 카드 한 장이다.
/// 카드: 주제·제목(원제·작가·시각) + 요지 / 핵심 내용(앞 몇 개만 펼침) / 결론 + 원문 버튼.
pub struct GoogleChatWebhook {
    pub agent: ureq::Agent,
    pub url: String,
}

impl Notifier for GoogleChatWebhook {
    fn notify(&self, items: &[DigestItem]) -> Result<()> {
        // send_json 은 들여쓰기를 넣어 크기가 1.5배로 늘어나므로 직접 직렬화해 보낸다.
        let body = fitted_message(items)?.to_string();
        let mut attempt = 0;
        loop {
            match self.agent.post(&self.url).content_type("application/json; charset=UTF-8").send(&body) {
                Ok(_) => return Ok(()),
                Err(ureq::Error::StatusCode(429)) if attempt < RATE_LIMIT_RETRIES => {
                    attempt += 1;
                    eprintln!("구글 챗 429 — 재시도 {attempt}/{RATE_LIMIT_RETRIES}");
                    thread::sleep(Duration::from_secs(1 << attempt));
                }
                Err(e) => return Err(e).context("구글 챗 웹훅 전송 실패"),
            }
        }
    }
}

/// 한 메시지에 들어갈 때까지, 핵심 항목이 가장 많은 글부터 마지막 항목을 하나씩 뺀다.
fn fitted_message(items: &[DigestItem]) -> Result<Value> {
    let mut items = items.to_vec();
    let mut dropped = 0;
    loop {
        let message = message(&items)?;
        let bytes = message.to_string().len();
        let longest = items
            .iter_mut()
            .filter_map(|item| item.summary.as_mut())
            .max_by_key(|summary| summary.points.len())
            .filter(|summary| !summary.points.is_empty());
        match longest {
            Some(summary) if bytes > MAX_MESSAGE_BYTES => {
                summary.points.pop();
                dropped += 1;
            }
            _ => {
                if dropped > 0 {
                    eprintln!("메시지 크기 한도 때문에 핵심 항목 {dropped}개를 뺌");
                }
                return Ok(message);
            }
        }
    }
}

fn message(items: &[DigestItem]) -> Result<Value> {
    let kst = FixedOffset::east_opt(9 * 3600).context("KST 오프셋")?;
    let cards: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            json!({
                "cardId": format!("medium-digest-{}", i + 1),
                "card": { "sections": sections(item, &kst) },
            })
        })
        .collect();
    Ok(json!({
        "text": format!(
            "📰 *Medium 데일리 다이제스트* · {} · 새 글 {}건",
            chrono::Utc::now().with_timezone(&kst).format("%m월 %d일"),
            items.len()
        ),
        "cardsV2": cards,
    }))
}

/// 카드 본문은 HTML 일부를 해석하므로 글에서 온 텍스트는 이스케이프한다.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn topic(article: &Article) -> (&'static str, [u8; 3]) {
    TOPICS
        .iter()
        .find(|(tag, ..)| article.tags.iter().any(|t| t.to_lowercase().replace(' ', "-") == *tag))
        .map_or(OTHER_TOPIC, |&(_, name, rgb)| (name, rgb))
}

fn sections(item: &DigestItem, kst: &FixedOffset) -> Vec<Value> {
    let article = &item.article;
    let (topic, [r, g, b]) = topic(article);
    let colored = |text: &str| format!("<font color=\"#{r:02x}{g:02x}{b:02x}\"><b>{text}</b></font>");
    let heading = |title: &str| format!("{}<br><b>{}</b>", colored(&format!("● {topic}")), escape(title));
    let numbered = |points: &[String], from: usize| {
        points
            .iter()
            .enumerate()
            .map(|(i, point)| format!("{} {}", colored(&format!("{}.", from + i + 1)), escape(point)))
            .collect::<Vec<_>>()
            .join("<br><br>")
    };
    let byline = format!(
        "{} · {}{}",
        escape(&article.author),
        article.published_at.with_timezone(kst).format("%m/%d %H:%M"),
        article.tags.iter().take(3).map(|tag| format!(" · #{}", escape(tag))).collect::<String>(),
    );
    let channel = |value: u8| f64::from(value) / 255.0;
    let link = json!({ "buttonList": { "buttons": [{
        "text": "원문 보기",
        "icon": { "materialIcon": { "name": "open_in_new" } },
        "color": { "red": channel(r), "green": channel(g), "blue": channel(b), "alpha": 1 },
        "onClick": { "openLink": { "url": article.url } },
    }] } });

    // 요약이 없으면 원문 제목과 피드 소개(이미 HTML)를 그대로 보여 준다.
    let Some(summary) = &item.summary else {
        return vec![json!({ "widgets": [
            { "decoratedText": {
                "text": heading(&article.title),
                "wrapText": true,
                "bottomLabel": byline,
            } },
            { "textParagraph": { "text": article.excerpt } },
            link,
        ] })];
    };

    let mut sections = vec![json!({ "widgets": [
        { "decoratedText": {
            "topLabel": escape(&article.title),
            "text": heading(&summary.title),
            "wrapText": true,
            "bottomLabel": byline,
        } },
        { "textParagraph": { "text": escape(&summary.gist) } },
    ] })];

    if !summary.points.is_empty() {
        let (shown, folded) = summary.points.split_at(VISIBLE_POINTS.min(summary.points.len()));
        let mut widgets = vec![json!({ "textParagraph": { "text": numbered(shown, 0) } })];
        if !folded.is_empty() {
            widgets.push(json!({ "textParagraph": { "text": numbered(folded, shown.len()) } }));
        }
        sections.push(json!({
            "header": colored(&format!("핵심 내용 {}가지", summary.points.len())),
            "collapsible": !folded.is_empty(),
            "uncollapsibleWidgetsCount": 1,
            "widgets": widgets,
        }));
    }

    // 마지막 구역: 결론, 본문 없이 쓴 정리라는 표시, 원문 버튼.
    let mut closing = Vec::new();
    if let Some(takeaway) = &summary.takeaway {
        closing.push(json!({ "decoratedText": {
            "startIcon": { "materialIcon": { "name": "lightbulb" } },
            "text": format!("{} {}", colored("결론"), escape(takeaway)),
            "wrapText": true,
        } }));
    }
    if article.body.is_none() {
        closing.push(json!({ "decoratedText": {
            "startIcon": { "materialIcon": { "name": "lock" } },
            "text": "<font color=\"#80868b\">본문 비공개 — 제목과 소개만으로 작성</font>",
            "wrapText": true,
        } }));
    }
    closing.push(link);
    sections.push(json!({ "widgets": closing }));
    sections
}

#[cfg(test)]
mod tests {
    use domain::Summary;

    use super::*;

    #[test]
    fn ten_long_articles_fit_in_one_message() {
        let item = DigestItem {
            article: Article {
                id: "a".into(),
                title: "Title".into(),
                url: "https://medium.com/p/a".into(),
                author: "author".into(),
                published_at: chrono::Utc::now(),
                excerpt: String::new(),
                tags: vec!["react".into()],
                body: Some("body".into()),
            },
            summary: Some(Summary {
                title: "제목".into(),
                gist: "요지".repeat(50),
                points: vec!["내용".repeat(60); 8],
                takeaway: Some("결론".repeat(30)),
            }),
        };
        let items = vec![item; 10];
        assert!(message(&items).unwrap().to_string().len() > MAX_MESSAGE_BYTES);

        let fitted = fitted_message(&items).unwrap();
        assert!(fitted.to_string().len() <= MAX_MESSAGE_BYTES);
        assert_eq!(fitted["cardsV2"].as_array().unwrap().len(), 10);
    }
}

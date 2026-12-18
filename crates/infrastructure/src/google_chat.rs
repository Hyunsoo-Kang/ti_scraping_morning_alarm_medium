use anyhow::{Context, Result};
use chrono::FixedOffset;
use domain::{DigestItem, Notifier};
use serde_json::json;

/// 메시지 하나에 담는 카드(글) 수 (메시지 크기 한도 32KB 를 넉넉히 밑돈다).
const CARDS_PER_MESSAGE: usize = 3;
/// 접지 않고 바로 보여 주는 핵심 항목 수 — 나머지는 "더보기" 뒤로 접는다.
const VISIBLE_POINTS: usize = 2;

/// 구글 챗 스페이스의 수신 웹훅 — 글 하나가 카드 한 장이다.
/// 카드: 제목(원제·작가·시각) + 요지 / 핵심 내용(앞 몇 개만 펼침) / 결론 + 원문 버튼.
pub struct GoogleChatWebhook {
    pub agent: ureq::Agent,
    pub url: String,
}

impl Notifier for GoogleChatWebhook {
    fn notify(&self, items: &[DigestItem]) -> Result<()> {
        // 카드 본문은 HTML 일부를 해석하므로 글에서 온 텍스트는 이스케이프한다.
        let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let numbered = |points: &[String], from: usize| {
            points
                .iter()
                .enumerate()
                .map(|(i, point)| format!("<b>{}.</b> {}", from + i + 1, escape(point)))
                .collect::<Vec<_>>()
                .join("<br><br>")
        };
        let kst = FixedOffset::east_opt(9 * 3600).context("KST 오프셋")?;

        for (page, chunk) in items.chunks(CARDS_PER_MESSAGE).enumerate() {
            let cards: Vec<_> = chunk
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let article = &item.article;
                    let byline = format!(
                        "{} · {}{}",
                        escape(&article.author),
                        article.published_at.with_timezone(&kst).format("%m/%d %H:%M"),
                        article.tags.iter().take(3).map(|tag| format!(" · #{}", escape(tag))).collect::<String>(),
                    );
                    let link = json!({ "buttonList": { "buttons": [{
                        "text": "원문 보기",
                        "icon": { "materialIcon": { "name": "open_in_new" } },
                        "onClick": { "openLink": { "url": article.url } },
                    }] } });

                    let sections = match &item.summary {
                        // 요약이 없으면 원문 제목과 피드 소개(이미 HTML)를 그대로 보여 준다.
                        None => vec![json!({ "widgets": [
                            { "decoratedText": {
                                "text": format!("<b>{}</b>", escape(&article.title)),
                                "wrapText": true,
                                "bottomLabel": byline,
                            } },
                            { "textParagraph": { "text": article.excerpt } },
                            link,
                        ] })],
                        Some(summary) => {
                            let mut sections = vec![json!({ "widgets": [
                                { "decoratedText": {
                                    "topLabel": escape(&article.title),
                                    "text": format!("<b>{}</b>", escape(&summary.title)),
                                    "wrapText": true,
                                    "bottomLabel": byline,
                                } },
                                { "textParagraph": { "text": escape(&summary.gist) } },
                            ] })];

                            if !summary.points.is_empty() {
                                let (shown, folded) =
                                    summary.points.split_at(VISIBLE_POINTS.min(summary.points.len()));
                                let mut widgets = vec![json!({ "textParagraph": { "text": numbered(shown, 0) } })];
                                if !folded.is_empty() {
                                    widgets.push(json!({ "textParagraph": { "text": numbered(folded, shown.len()) } }));
                                }
                                sections.push(json!({
                                    "header": format!("핵심 내용 {}가지", summary.points.len()),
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
                                    "topLabel": "결론",
                                    "text": escape(takeaway),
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
                    };
                    json!({
                        "cardId": format!("medium-digest-{}", page * CARDS_PER_MESSAGE + i + 1),
                        "card": { "sections": sections },
                    })
                })
                .collect();

            // 첫 메시지에만 머리말을 붙인다.
            let mut message = json!({ "cardsV2": cards });
            if page == 0 {
                message["text"] = json!(format!(
                    "📰 *Medium 데일리 다이제스트* · {} · 새 글 {}건",
                    chrono::Utc::now().with_timezone(&kst).format("%m월 %d일"),
                    items.len()
                ));
            }
            self.agent.post(&self.url).send_json(message).context("구글 챗 웹훅 전송 실패")?;
        }
        Ok(())
    }
}

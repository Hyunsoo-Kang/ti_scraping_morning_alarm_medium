use anthropic::types::beta::messages::{
    BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, MessageCreateParams,
};
use anyhow::{Context, Result, anyhow};
use domain::{Article, Summarizer, Summary};

const SYSTEM: &str = "\
너는 영어 기술 블로그 글을 한국 개발자에게 전달하는 에디터다.
입력은 Medium 글 하나(JSON)이고 제목(title)·소개 한 줄(excerpt)·태그(tags)·본문(body)이 들어 있다. body 는 null 일 수 있다.

title_ko: 자연스러운 한국어 제목. 기술 용어·제품명은 원어를 유지한다.

body 가 있으면 본문 전체를 읽고, 원문을 열지 않아도 글의 내용을 알 수 있게 처음부터 끝까지의 흐름을 빠짐없이 담아 정리한다.
- gist_ko: 글의 요지 한두 문장.
- points_ko: 핵심 내용 4~5개. 항목마다 짧은 한두 문장이고 글의 흐름 순서를 따른다.
  글에 나온 구체적 수치·도구 이름·예시는 살린다. 번역이 아니라 정리이며, 본문에 없는 내용은 넣지 않는다.
- takeaway_ko: 결론이나 시사점 한 문장.

body 가 null 이면 제목·소개·태그만으로 쓴다.
- gist_ko: 이 글이 무엇을 다루는지 2~3문장. 주어진 정보에 없는 구체적 사실(수치, 결론, 사례)은 지어내지 않고,
  소개가 중간에 끊겨 있으면 끊긴 부분을 추측해 채우지 않는다.
- points_ko 는 빈 배열, takeaway_ko 는 null.

모든 값은 평문이다. 마크다운 기호(#, **, 백틱)나 글머리 기호·번호를 붙이지 않는다.";

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Output {
    title_ko: String,
    gist_ko: String,
    points_ko: Vec<String>,
    takeaway_ko: Option<String>,
}

/// Claude 로 글 하나를 한글로 정리한다.
pub struct ClaudeSummarizer {
    client: anthropic::Client,
    // 포트는 동기, SDK 는 비동기 전용이라 어댑터가 런타임을 갖는다.
    runtime: tokio::runtime::Runtime,
    model: String,
}

impl ClaudeSummarizer {
    /// 자격 증명은 SDK 가 환경에서 찾는다 (`ANTHROPIC_API_KEY` 또는 `ant auth login`).
    pub fn from_env(model: String) -> Result<Self> {
        Ok(Self {
            client: anthropic::Client::from_env()?,
            runtime: tokio::runtime::Builder::new_current_thread().enable_all().build()?,
            model,
        })
    }
}

impl Summarizer for ClaudeSummarizer {
    fn summarize(&self, article: &Article) -> Result<Summary> {
        let input = serde_json::json!({
            "title": article.title,
            "excerpt": article.excerpt,
            "tags": article.tags,
            "body": article.body,
        });
        let params = MessageCreateParams::new(self.model.as_str(), [BetaMessageParam::user(input.to_string())], 16000)
            .system(SYSTEM)
            .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
            // 안전 분류기가 거절하면 서버가 다른 모델로 한 번 더 시도한다.
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default);

        let reply = self
            .runtime
            .block_on(async { self.client.beta().messages().parse::<Output>(params).await })
            .context("Claude API 호출 실패")?;
        let output = reply.parsed_output.map_err(|e| anyhow!("Claude 응답을 읽지 못함: {e}"))?;

        Ok(Summary {
            title: output.title_ko,
            gist: output.gist_ko,
            points: output.points_ko,
            takeaway: output.takeaway_ko,
        })
    }
}

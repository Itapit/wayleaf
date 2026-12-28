//! Claude, for the photos the person approved and nothing else.

use anthropic::transport::HttpClient;
use anthropic::types::beta::messages::{
    BetaBase64ImageSource, BetaBase64ImageSourceMediaType, BetaContentBlockParam, BetaEffortLevel,
    BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, MessageCreateParams,
};
use anthropic::types::beta::AnthropicBeta;
use anthropic::Client;
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use serde::Deserialize;

/// A photo as it is sent: made smaller, with nothing in it but the picture.
pub struct Sent {
    pub jpeg: Vec<u8>,
    /// "Chania, in the evening".
    pub about: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DayWords {
    /// One for each photo, in the order given.
    pub captions: Vec<String>,
    /// Two or three sentences about the day.
    pub story: String,
}

pub struct Claude {
    client: Client,
    model: String,
}

impl Claude {
    /// Made by [`crate::app::App::claude`] alone, which checks that it may be.
    pub(crate) fn new(key: &str, model: &str) -> Result<Self> {
        let client = Client::builder()
            .api_key(key)
            .build()
            .map_err(|_| anyhow!("That key can't be used"))?;
        Ok(Self {
            client,
            model: model.to_string(),
        })
    }

    /// Over another line, for tests.
    pub fn over(http: impl HttpClient, model: &str) -> Result<Self> {
        let client = Client::builder()
            .api_key("test-key")
            .max_retries(0)
            .http_client(http)
            .build()?;
        Ok(Self {
            client,
            model: model.to_string(),
        })
    }

    /// Captions for a day's approved photos, and a few words about the day.
    pub async fn write(&self, rules: &str, day: &str, photos: &[Sent]) -> Result<DayWords> {
        let mut content = Vec::with_capacity(photos.len() * 2 + 1);
        for (i, photo) in photos.iter().enumerate() {
            content.push(BetaContentBlockParam::text(format!(
                "Photo {}: {}",
                i + 1,
                photo.about
            )));
            let source = BetaBase64ImageSource::builder()
                .data(base64::engine::general_purpose::STANDARD.encode(&photo.jpeg))
                .media_type(BetaBase64ImageSourceMediaType::Jpeg)
                .build();
            content.push(BetaContentBlockParam::image(source));
        }
        content.push(BetaContentBlockParam::text(format!(
            "{day}\n\nWrite a caption for each of the {} photos, in order, and the day's story.",
            photos.len()
        )));
        let params =
            MessageCreateParams::new(self.model.as_str(), [BetaMessageParam::user(content)], 4000)
                .system(rules.to_string())
                .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
                // A photo one model won't describe goes to another by itself.
                .fallbacks(BetaFallbacksParam::Default)
                .betas(vec![AnthropicBeta::ServerSideFallback2026_07_01]);
        let reply = self
            .client
            .beta()
            .messages()
            .parse::<DayWords>(params)
            .await
            .map_err(|e| said(e.status().map(|s| s.as_u16())))?;
        let words = reply.parsed_output.map_err(|e| {
            tracing::warn!("no captions from Claude: {e}");
            anyhow!("Claude didn't caption these photos. Try again, or caption them yourself")
        })?;
        if words.captions.len() != photos.len() {
            bail!("Claude's captions didn't match the photos. Try again");
        }
        Ok(words)
    }
}

/// What went wrong, for someone who isn't a programmer.
fn said(status: Option<u16>) -> anyhow::Error {
    anyhow!(match status {
        Some(401 | 403) => "Claude refused the key. Check it in Settings",
        Some(400) => "Claude couldn't take that request. The account may be out of credit, or need 30-day data retention for this model",
        Some(429) => "Claude is getting too many requests from this key. Wait a minute and try again",
        Some(_) => "Claude is having trouble. Try again in a while",
        None => "Claude couldn't be reached. Is this computer online?",
    })
}

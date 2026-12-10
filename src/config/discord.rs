use reqwest::Client;
use std::fmt::Write;
use std::sync::Arc;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{layer::Context, Layer};

#[derive(Clone)]
pub struct DiscordLayer {
    webhook_url: Arc<String>,
    client: Client,
}

impl DiscordLayer {
    pub fn new(webhook_url: &str) -> Self {
        Self {
            webhook_url: Arc::new(webhook_url.to_string()),
            client: Client::new(),
        }
    }
}

impl<S> Layer<S> for DiscordLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            let mut log = String::new();
            struct Visitor<'a> {
                output: &'a mut String,
                user_agent: Option<String>,
                ip: Option<String>,
                url: Option<String>,
                status: Option<u16>,
            }
            impl<'a> Visit for Visitor<'a> {
                fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                    let name = field.name();
                    let value_str = format!("{value:?}");
                    match name {
                        "user_agent" => {
                            self.user_agent = Some(value_str.trim_matches('"').to_string())
                        }
                        "ip" => self.ip = Some(value_str.trim_matches('"').to_string()),
                        "url" => self.url = Some(value_str.trim_matches('"').to_string()),
                        "status" | "status_code" => {
                            if let Ok(code) = value_str.parse::<u16>() {
                                self.status = Some(code);
                            }
                        }
                        _ => {
                            let _ = write!(self.output, "{}={:?} ", field.name(), value);
                        }
                    }
                }
            }
            let mut visitor = Visitor {
                output: &mut log,
                user_agent: None,
                ip: None,
                url: None,
                status: None,
            };
            event.record(&mut visitor);
            let message = format!(
                "❗ **Error log**\n\
                ```rust\n\
                Target: {}\n\
                Level: {}\n\
                URL: {}\n\
                IP: {}\n\
                User-Agent: {}\n\
                Status: {}\n\
                Detail: {}\n\
                ```",
                event.metadata().target(),
                event.metadata().level(),
                visitor.url.unwrap_or_else(|| "N/A".to_string()),
                visitor.ip.unwrap_or_else(|| "N/A".to_string()),
                visitor.user_agent.unwrap_or_else(|| "N/A".to_string()),
                visitor.status.unwrap_or(0),
                log
            );
            let webhook = self.webhook_url.clone();
            let client = self.client.clone();
            tokio::spawn(async move {
                let _ = client
                    .post(&*webhook)
                    .json(&serde_json::json!({
                        "content": message
                    }))
                    .send()
                    .await;
            });
        }
    }
}

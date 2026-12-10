use lettre::{
    message::{header::ContentType, Mailbox, Message, SinglePart},
    transport::smtp::authentication::Credentials,
    SmtpTransport, Transport,
};
use tera::{Context, Tera};

pub struct EmailService;

impl EmailService {
    pub fn send_email(
        from_address: &str,
        to_address: &str,
        subject: &str,
        template_path: &str,
        template_name: &str,
        context_data: &Context,
        smtp_user: &str,
        smtp_pass: &str,
        smtp_server: &str,
    ) -> Result<(), String> {
        let tera = Tera::new(template_path).map_err(|e| format!("Template error: {}", e))?;

        let rendered_html = tera
            .render(template_name, context_data)
            .map_err(|e| format!("Render error: {}", e))?;

        let from_mailbox: Mailbox = from_address
            .parse()
            .map_err(|e| format!("From address parse error: {}", e))?;

        let to_mailbox: Mailbox = to_address
            .parse()
            .map_err(|e| format!("To address parse error: {}", e))?;

        let email = Message::builder()
            .from(from_mailbox)
            .to(to_mailbox)
            .subject(subject)
            .singlepart(
                SinglePart::builder()
                    .header(ContentType::TEXT_HTML)
                    .body(rendered_html),
            )
            .map_err(|e| format!("Email build error: {}", e))?;

        let creds = Credentials::new(smtp_user.to_string(), smtp_pass.to_string());

        let mailer = SmtpTransport::relay(smtp_server)
            .map_err(|e| format!("SMTP setup error: {}", e))?
            .credentials(creds)
            .build();

        mailer
            .send(&email)
            .map(|_| ())
            .map_err(|e| format!("Failed to send email: {}", e))
    }
}

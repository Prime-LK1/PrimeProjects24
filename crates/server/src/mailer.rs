//! Outgoing email. With SMTP configured, mail goes through it. Without SMTP
//! (development), each email is written to `<DATA_DIR>/dev-mail/` and logged.

use crate::config::{Config, SmtpConfig};
use anyhow::{Context, Result};
use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use std::path::PathBuf;

pub struct Mailer {
    transport: Option<AsyncSmtpTransport<Tokio1Executor>>,
    from: Mailbox,
    dev_dir: PathBuf,
    public_url: String,
}

impl Mailer {
    pub fn new(cfg: &Config) -> Result<Self> {
        let transport = match &cfg.smtp {
            Some(s) => Some(build_transport(s)?),
            None => {
                tracing::warn!(
                    "SMTP_HOST not set: emails will be written to {}/dev-mail instead of sent",
                    cfg.data_dir.display()
                );
                None
            }
        };
        Ok(Mailer {
            transport,
            from: cfg
                .mail_from
                .parse()
                .context("MAIL_FROM is not a valid address")?,
            dev_dir: cfg.data_dir.join("dev-mail"),
            public_url: cfg.public_url.clone(),
        })
    }

    pub async fn send(
        &self,
        to_email: &str,
        to_name: &str,
        subject: &str,
        body: &str,
    ) -> Result<()> {
        let to: Mailbox = format!("{to_name} <{to_email}>")
            .parse()
            .or_else(|_| to_email.parse())
            .context("invalid recipient address")?;
        match &self.transport {
            Some(t) => {
                let msg = Message::builder()
                    .from(self.from.clone())
                    .to(to)
                    .subject(subject)
                    .header(ContentType::TEXT_PLAIN)
                    .body(body.to_string())?;
                t.send(msg).await.context("SMTP send failed")?;
            }
            None => {
                tokio::fs::create_dir_all(&self.dev_dir).await?;
                let safe: String = to_email
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '_' })
                    .collect();
                let file = self
                    .dev_dir
                    .join(format!("{}-{}.txt", crate::db::now_ms(), safe));
                tokio::fs::write(&file, format!("To: {to}\nSubject: {subject}\n\n{body}\n"))
                    .await?;
                tracing::info!(
                    "[dev-mail] to={to_email} subject={subject:?} file={}",
                    file.display()
                );
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ templates

    pub async fn send_welcome(
        &self,
        email: &str,
        name: &str,
        otp: &str,
        valid_hours: i64,
    ) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             An account has been created for you on PrimeProjects24.\n\n\
             Email:              {email}\n\
             One-time password:  {otp}\n\n\
             This password is valid for {valid_hours} hours. You will be asked to choose\n\
             your own password when you first sign in.\n\n\
             Server: {}\n\n— PrimeProjects24",
            self.public_url
        );
        self.send(email, name, "Your PrimeProjects24 account", &body)
            .await
    }

    pub async fn send_admin_reset(
        &self,
        email: &str,
        name: &str,
        otp: &str,
        by: &str,
        valid_hours: i64,
    ) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Your PrimeProjects24 password was reset by {by}.\n\n\
             New one-time password:  {otp}\n\n\
             It is valid for {valid_hours} hours. You will be asked to choose a new\n\
             password when you sign in. All your devices have been signed out.\n\n— PrimeProjects24"
        );
        self.send(
            email,
            name,
            "Your PrimeProjects24 password was reset",
            &body,
        )
        .await
    }

    pub async fn send_reset_code(&self, email: &str, name: &str, code: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Use this code to reset your PrimeProjects24 password:\n\n    {code}\n\n\
             The code expires in 15 minutes. If you did not ask for this, you can ignore this email.\n\n— PrimeProjects24"
        );
        self.send(email, name, "PrimeProjects24 password reset code", &body)
            .await
    }

    pub async fn send_signup_code(&self, email: &str, name: &str, code: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Your PrimeProjects24 sign-up code is:\n\n    {code}\n\n\
             Enter it in the app to confirm your email and choose your password.\n\
             The code expires in 30 minutes. If you didn't try to sign up, ignore this email.\n\n— PrimeProjects24"
        );
        self.send(email, name, "Your PrimeProjects24 sign-up code", &body)
            .await
    }

    pub async fn send_signup_exists(&self, email: &str, name: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Someone tried to create a PrimeProjects24 account with this email, but you already have one.\n\
             If you forgot your password, use 'Forgot password?' on the sign-in screen.\n\n— PrimeProjects24"
        );
        self.send(
            email,
            name,
            "You already have a PrimeProjects24 account",
            &body,
        )
        .await
    }

    pub async fn send_signup_approved(&self, email: &str, name: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Good news — an administrator approved your PrimeProjects24 account.\n\
             You can now sign in with your email and the password you chose.\n\n\
             Server: {}\n\n— PrimeProjects24",
            self.public_url
        );
        self.send(
            email,
            name,
            "Your PrimeProjects24 account is approved",
            &body,
        )
        .await
    }

    pub async fn send_signup_rejected(&self, email: &str, name: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Your request for a PrimeProjects24 account was not approved.\n\
             If you think this is a mistake, please contact your administrator.\n\n— PrimeProjects24"
        );
        self.send(email, name, "Your PrimeProjects24 sign-up", &body)
            .await
    }

    pub async fn send_file_expiry_warning(&self, email: &str, name: &str, file_name: &str, size: &str, when: &str) -> Result<()> {
        let body = format!(
            "Hello {name},\n\n\
             Your file \"{file_name}\" ({size}) is larger than 20 MB, so it will be deleted from\n\
             PrimeProjects24 on {when}.\n\n\
             If you still need it, open the chat or task and download it before then.\n\n— PrimeProjects24"
        );
        self.send(email, name, &format!("\"{file_name}\" will be deleted on {when}"), &body).await
    }
}

fn build_transport(s: &SmtpConfig) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
    let builder = match s.security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&s.host)?,
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.host)?,
    };
    let mut builder = builder.port(s.port);
    if !s.username.is_empty() {
        builder = builder.credentials(Credentials::new(s.username.clone(), s.password.clone()));
    }
    Ok(builder.build())
}

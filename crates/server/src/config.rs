use anyhow::{bail, Context, Result};
use std::path::PathBuf;

/// Server configuration, read from environment variables (or a `.env` file).
#[derive(Clone, Debug)]
pub struct Config {
    pub bind_addr: String,
    pub database_url: String,
    pub data_dir: PathBuf,
    pub jwt_secret: String,
    pub public_url: String,
    pub smtp: Option<SmtpConfig>,
    pub mail_from: String,
    pub super_admin_email: Option<String>,
    pub super_admin_name: String,
    pub members_can_create_tasks: bool,
    pub access_token_minutes: i64,
    pub refresh_token_days: i64,
    pub otp_valid_hours: i64,
}

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    /// "starttls" (port 587, default), "tls" (port 465) or "none" (local relay).
    pub security: String,
}

fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn var_or(name: &str, default: &str) -> String {
    var(name).unwrap_or_else(|| default.to_string())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let data_dir = PathBuf::from(var_or("DATA_DIR", "./data"));
        let database_url = var("DATABASE_URL")
            .unwrap_or_else(|| format!("sqlite://{}/prime.db", data_dir.display()));

        let jwt_secret =
            var("JWT_SECRET").context("JWT_SECRET must be set (use a long random string)")?;
        if jwt_secret.len() < 32 {
            bail!("JWT_SECRET must be at least 32 characters");
        }

        let smtp = match var("SMTP_HOST") {
            Some(host) => Some(SmtpConfig {
                host,
                port: var_or("SMTP_PORT", "587")
                    .parse()
                    .context("SMTP_PORT must be a number")?,
                username: var_or("SMTP_USERNAME", ""),
                password: var_or("SMTP_PASSWORD", ""),
                security: var_or("SMTP_SECURITY", "starttls").to_lowercase(),
            }),
            None => None,
        };

        Ok(Config {
            bind_addr: var_or("BIND_ADDR", "0.0.0.0:8080"),
            database_url,
            data_dir,
            jwt_secret,
            public_url: var_or("PUBLIC_URL", "http://localhost:8080"),
            smtp,
            mail_from: var_or("MAIL_FROM", "PrimeProjects24 <no-reply@prime.local>"),
            super_admin_email: var("SUPER_ADMIN_EMAIL"),
            super_admin_name: var_or("SUPER_ADMIN_NAME", "Super Admin"),
            members_can_create_tasks: var_or("MEMBERS_CAN_CREATE_TASKS", "false") == "true",
            access_token_minutes: var_or("ACCESS_TOKEN_MINUTES", "15").parse().unwrap_or(15),
            refresh_token_days: var_or("REFRESH_TOKEN_DAYS", "30").parse().unwrap_or(30),
            otp_valid_hours: var_or("OTP_VALID_HOURS", "24").parse().unwrap_or(24),
        })
    }
}

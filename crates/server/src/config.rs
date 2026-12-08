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
    /// Offset used when times are written into emails, notifications and chat messages.
    pub utc_offset_minutes: i64,
    /// Self-registration: "off", "approval" (default) or "open".
    pub signup_mode: String,
    /// If not empty, only these email domains may sign up (e.g. prime.lk).
    pub allowed_email_domains: Vec<String>,
    /// Firebase service-account JSON for mobile push notifications.
    pub fcm_service_account_file: Option<String>,
    /// Lowest role that may run task reports (member / manager / admin / super_admin).
    pub report_min_role: String,
    /// Lets the GitHub build announce new app versions (POST /api/app-version). Unset = off.
    pub app_release_token: Option<String>,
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

/// "+05:30" → 330, "-04:00" → -240
fn parse_offset(s: &str) -> Option<i64> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => (1, s),
    };
    let (h, m) = rest.split_once(':').unwrap_or((rest, "0"));
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 14 && m < 60).then_some(sign * (h * 60 + m))
}

fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| unquote(v.trim()).trim().to_string())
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

        // DEV_MAIL=true writes emails to DATA_DIR/dev-mail instead of sending them (local testing).
        let dev_mail = var_or("DEV_MAIL", "false") == "true";
        let smtp = match var("SMTP_HOST").filter(|_| !dev_mail) {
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
            signup_mode: match var_or("SIGNUP_MODE", "approval").to_lowercase().as_str() {
                m @ ("off" | "approval" | "open") => m.to_string(),
                other => bail!("SIGNUP_MODE must be off, approval or open (got {other:?})"),
            },
            allowed_email_domains: var_or("ALLOWED_EMAIL_DOMAINS", "")
                .split(',')
                .map(|d| d.trim().trim_start_matches('@').to_lowercase())
                .filter(|d| !d.is_empty())
                .collect(),
            fcm_service_account_file: var("FCM_SERVICE_ACCOUNT_FILE"),
            report_min_role: match var_or("REPORT_MIN_ROLE", "manager").as_str() {
                r @ ("member" | "manager" | "admin" | "super_admin") => r.to_string(),
                other => bail!("REPORT_MIN_ROLE must be member, manager, admin or super_admin (got {other:?})"),
            },
            app_release_token: var("APP_RELEASE_TOKEN"),
            utc_offset_minutes: parse_offset(&var_or("UTC_OFFSET", "+05:30"))
                .context("UTC_OFFSET must look like +05:30")?,
        })
    }
}

/// Removes one pair of matching surrounding quotes. Docker (`env_file:` in compose/stack files)
/// passes `KEY="a b"` through with the quotes, unlike our own .env loader.
pub(crate) fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
            return &v[1..v.len() - 1];
        }
    }
    v
}

#[cfg(test)]
mod unquote_tests {
    use super::unquote;

    #[test]
    fn strips_docker_quotes() {
        assert_eq!(unquote("\"abcd efgh ijkl mnop\""), "abcd efgh ijkl mnop");
        assert_eq!(unquote("'x y'"), "x y");
        assert_eq!(unquote("PrimeProjects24 <a@b.lk>"), "PrimeProjects24 <a@b.lk>");
        assert_eq!(unquote("\""), "\"");
        assert_eq!(unquote("pa\"ss"), "pa\"ss");
    }
}

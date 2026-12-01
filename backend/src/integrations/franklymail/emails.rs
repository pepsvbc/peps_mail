//! Paired HTML/plain-text templates used by SMTP's multipart/alternative builder.
use super::config::Config;
use crate::error::AppError;

/// Missing or unsupported UI languages fall back to French.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    #[default]
    #[serde(other)]
    Fr,
}

pub struct EmailTemplate {
    text: [String; 2],
    html: [String; 2],
    welcome: bool,
}

fn load(path: &str, default: &str) -> Result<String, AppError> {
    let content = if path.is_empty() {
        default.into()
    } else {
        std::fs::read_to_string(path)
            .map_err(|_| AppError::InternalError("Cannot read FranklyMail email template".into()))?
    };
    if !content.contains("{{link}}") {
        return Err(AppError::InternalError(
            "Each FranklyMail email template must contain {{link}}".into(),
        ));
    }
    Ok(content)
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

impl EmailTemplate {
    pub fn welcome(config: &Config) -> Result<Self, AppError> {
        Ok(Self {
            welcome: true,
            text: [
                load(
                    &config.welcome_template_path,
                    include_str!("templates/welcome.txt"),
                )?,
                load(
                    &config.welcome_template_path,
                    include_str!("templates/welcome.en.txt"),
                )?,
            ],
            html: [
                load(
                    &config.welcome_html_template_path,
                    include_str!("templates/welcome.html"),
                )?,
                load(
                    &config.welcome_html_template_path,
                    include_str!("templates/welcome.en.html"),
                )?,
            ],
        })
    }

    pub fn reset(config: &Config) -> Result<Self, AppError> {
        Ok(Self {
            welcome: false,
            text: [
                load(
                    &config.reset_template_path,
                    include_str!("templates/reset.txt"),
                )?,
                load(
                    &config.reset_template_path,
                    include_str!("templates/reset.en.txt"),
                )?,
            ],
            html: [
                load(
                    &config.reset_html_template_path,
                    include_str!("templates/reset.html"),
                )?,
                load(
                    &config.reset_html_template_path,
                    include_str!("templates/reset.en.html"),
                )?,
            ],
        })
    }

    pub fn subject(&self, language: Language) -> &'static str {
        match (self.welcome, language) {
            (true, Language::Fr) => "Bienvenue — choisissez votre mot de passe",
            (true, Language::En) => "Welcome — choose your mailbox password",
            (false, Language::Fr) => "Réinitialisez le mot de passe de votre messagerie",
            (false, Language::En) => "Reset your mailbox password",
        }
    }

    pub fn render(&self, mailbox: &str, link: &str, language: Language) -> (String, String) {
        let index = usize::from(language == Language::En);
        let text = self.text[index]
            .replace("{{mailbox}}", mailbox)
            .replace("{{link}}", link);
        let html = self.html[index]
            .replace("{{mailbox}}", &escape_html(mailbox))
            .replace("{{link}}", &escape_html(link));
        (text, html)
    }
}

/// Security notices about administrator changes. Fixed wording, no links and
/// no addresses other than the mailbox itself and, for forwarding, the target
/// its owner needs to recognise.
pub enum Notice<'a> {
    RecoveryChanged,
    ForwardingChanged { address: &'a str, keep_copy: bool },
}

pub struct RenderedNotice {
    pub subject: &'static str,
    pub text: String,
    pub html: String,
}

impl Notice<'_> {
    pub fn render(&self, mailbox: &str, language: Language) -> RenderedNotice {
        let (subject, message) = match (self, language) {
            (Notice::RecoveryChanged, Language::Fr) => (
                "Votre adresse de récupération a été modifiée",
                "Un administrateur a modifié l’adresse personnelle qui reçoit les liens de réinitialisation de votre mot de passe. Les liens envoyés à l’ancienne adresse ne sont plus valables.".to_string(),
            ),
            (Notice::ForwardingChanged { address, keep_copy }, Language::Fr) => (
                "Le transfert automatique de vos e-mails a été modifié",
                format!("Vos nouveaux messages sont désormais transférés vers {address}{}.",
                    if *keep_copy { ", et une copie est conservée dans votre boîte mail" }
                    else { ", sans conserver de copie dans votre boîte mail" }),
            ),
            (Notice::RecoveryChanged, Language::En) => (
                "Your mailbox recovery address was changed",
                "An administrator changed the personal email address that receives password reset links for this mailbox. Links already sent to the previous address no longer work.".to_string(),
            ),
            (Notice::ForwardingChanged { address, keep_copy }, Language::En) => (
                "Automatic forwarding was changed for your mailbox",
                format!(
                    "An administrator changed automatic forwarding for this mailbox. New incoming messages are now forwarded to {address}{}.",
                    if *keep_copy {
                        ", and a copy is kept in the mailbox"
                    } else {
                        " and are not kept in the mailbox"
                    }
                ),
            ),
        };
        let (text_template, html_template) = match language {
            Language::Fr => (
                include_str!("templates/notice.txt"),
                include_str!("templates/notice.html"),
            ),
            Language::En => (
                include_str!("templates/notice.en.txt"),
                include_str!("templates/notice.en.html"),
            ),
        };
        let text = text_template
            .replace("{{title}}", subject)
            .replace("{{mailbox}}", mailbox)
            .replace("{{message}}", &message);
        let html = html_template
            .replace("{{title}}", subject)
            .replace("{{mailbox}}", &escape_html(mailbox))
            .replace("{{message}}", &escape_html(&message));
        RenderedNotice {
            subject,
            text,
            html,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_emails_match_language_brand_and_expiry() {
        assert_eq!(Language::default(), Language::Fr);
        assert_eq!(
            serde_json::from_str::<Language>("\"de\"").unwrap(),
            Language::Fr
        );
        for (language, code, expiry) in [
            (Language::Fr, "fr", "24 heures"),
            (Language::En, "en", "24 hours"),
        ] {
            let welcome = EmailTemplate::welcome(&Config::default()).unwrap();
            let reset = EmailTemplate::reset(&Config::default()).unwrap();
            let (text, html) = welcome.render(
                "user@example.com",
                "https://example.com/#token=example",
                language,
            );
            assert!(text.contains(expiry));
            assert!(html.contains(expiry));
            assert!(html.contains(&format!("lang=\"{code}\"")));
            assert!(text.contains("Mail · PEPS VBC"));
            assert!(html.contains("#731d7b"));
            assert!(!html.contains("#2457d6"));
            assert!(!html.contains("{{"));
            let (text, html) = reset.render(
                "user@example.com",
                "https://example.com/#token=example",
                language,
            );
            assert!(text.contains("15 minutes"));
            assert!(html.contains("15 minutes"));
            if language == Language::Fr {
                assert!(welcome.subject(language).starts_with("Bienvenue"));
                assert!(reset.subject(language).starts_with("Réinitialisez"));
                assert!(text.contains("Réinitialiser mon mot de passe"));
            }
            for notice in [
                Notice::RecoveryChanged,
                Notice::ForwardingChanged {
                    address: "personal@example.org",
                    keep_copy: true,
                },
            ] {
                let rendered = notice.render("user@example.com", language);
                assert!(rendered.html.contains(&format!("lang=\"{code}\"")));
                assert!(rendered.text.contains(rendered.subject));
                assert!(!rendered.html.contains("{{"));
                assert!(!rendered.html.contains("href"));
            }
        }
    }

    /// Run explicitly with `cargo test export_email_previews -- --ignored`.
    #[test]
    #[ignore = "Writes local previews to target/email-previews"]
    fn export_email_previews() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/email-previews");
        std::fs::create_dir_all(&dir).unwrap();
        let mut previews = Vec::new();
        for (language, code) in [(Language::Fr, "fr"), (Language::En, "en")] {
            for (kind, template) in [
                (
                    "welcome",
                    EmailTemplate::welcome(&Config::default()).unwrap(),
                ),
                ("reset", EmailTemplate::reset(&Config::default()).unwrap()),
            ] {
                let (text, html) = template.render(
                    "user@pepsvbc.ch",
                    "https://mail.example.com/franklymail-recovery#token=example-preview",
                    language,
                );
                std::fs::write(dir.join(format!("{kind}-{code}.html")), &html).unwrap();
                previews.push(serde_json::json!({"kind":kind,"language":code,"subject":template.subject(language),"text":text,"html":html}));
            }
            for (kind, notice) in [
                ("recovery", Notice::RecoveryChanged),
                (
                    "forwarding",
                    Notice::ForwardingChanged {
                        address: "personal@example.org",
                        keep_copy: true,
                    },
                ),
            ] {
                let rendered = notice.render("user@pepsvbc.ch", language);
                std::fs::write(dir.join(format!("{kind}-{code}.html")), &rendered.html).unwrap();
                previews.push(serde_json::json!({"kind":kind,"language":code,"subject":rendered.subject,"text":rendered.text,"html":rendered.html}));
            }
        }
        std::fs::write(
            dir.join("previews.json"),
            serde_json::to_string_pretty(&previews).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn notices_are_escaped_and_contain_no_links() {
        let rendered = Notice::ForwardingChanged {
            address: "a&b@example.org",
            keep_copy: false,
        }
        .render("me<x>@example.com", Language::En);
        assert!(rendered.text.contains("a&b@example.org"));
        assert!(rendered.text.contains("not kept"));
        assert!(rendered.html.contains("a&amp;b@example.org"));
        assert!(rendered.html.contains("me&lt;x&gt;@example.com"));
        assert!(!rendered.html.contains("{{"));
        assert!(!rendered.html.contains("href"));
        let recovery = Notice::RecoveryChanged.render("me@example.com", Language::En);
        assert!(recovery.text.contains("me@example.com"));
        assert!(!recovery.text.contains("{{"));
    }

    #[test]
    fn both_templates_have_a_button_visible_url_and_matching_plain_text() {
        let config = Config::default();
        for template in [
            EmailTemplate::welcome(&config).unwrap(),
            EmailTemplate::reset(&config).unwrap(),
        ] {
            let link = "https://mail.example.com/franklymail-recovery#token=example-token";
            let (text, html) = template.render("member@example.com", link, Language::En);
            assert!(text.contains(link));
            assert_eq!(html.matches(&format!("href=\"{link}\"")).count(), 2);
            assert!(html.contains(&format!(">{link}</a>")));
            assert!(html.contains("bgcolor=\"#731d7b\""));
            assert!(text.contains("member@example.com"));
            assert!(html.contains("member@example.com"));
            assert!(!html.contains("{{"));
        }
    }

    #[test]
    fn html_substitutions_are_escaped_without_changing_plain_text() {
        let template = EmailTemplate::reset(&Config::default()).unwrap();
        let (text, html) = template.render(
            "a&b@example.com",
            "https://example.com/a?x=1&y=\"quoted\"#token=x",
            Language::En,
        );
        assert!(text.contains("a&b@example.com"));
        assert!(html.contains("a&amp;b@example.com"));
        assert!(html.contains("x=1&amp;y=&quot;quoted&quot;#token=x"));
        assert!(!html.contains("y=\"quoted\""));
    }

    #[test]
    fn custom_html_and_text_paths_are_independent_and_require_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("welcome.html");
        std::fs::write(
            &path,
            "<p>Custom {{mailbox}} <a href=\"{{link}}\">Open</a></p>",
        )
        .unwrap();
        let config = Config {
            welcome_html_template_path: path.to_str().unwrap().into(),
            ..Default::default()
        };
        let (text, html) = EmailTemplate::welcome(&config).unwrap().render(
            "a@example.com",
            "https://example.com/reset",
            Language::En,
        );
        assert!(text.contains("Welcome to your mailbox"));
        assert!(html.starts_with("<p>Custom a@example.com"));
        std::fs::write(path, "<p>Missing link</p>").unwrap();
        assert!(EmailTemplate::welcome(&config).is_err());
    }
}

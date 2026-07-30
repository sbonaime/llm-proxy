//! # Disposition d'une ligne de journal console
//!
//! Le formatteur par défaut de `tracing-subscriber` écrit le contexte de spans
//! juste avant le message, ce qui repousse l'icône loin du niveau :
//!
//! ```text
//! 2026-07-30T09:31:04Z  INFO http{GET /v1/models}: 📚 /v1/models: 6 modèle(s)
//! ```
//!
//! L'icône est justement ce qui permet de reconnaître d'un coup d'oeil la
//! nature d'une ligne dans un journal qui défile. Ce module la remonte au
//! contact du niveau, avant le contexte de spans :
//!
//! ```text
//! 2026-07-30T09:31:04Z  INFO 📚 http{GET /v1/models}: /v1/models: 6 modèle(s)
//! ```
//!
//! Il faut pour cela un [`FormatEvent`] complet, le formatteur par défaut
//! n'exposant aucun réglage d'ordre. Les autres éléments sont donc reproduits
//! à l'identique : horodatage atténué, niveau sur cinq colonnes et coloré comme
//! d'ordinaire, contexte de spans terminé par deux points. La cible et
//! l'identifiant de fil restent absents, comme avant.

use nu_ansi_term::{Color, Style};
use std::fmt;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, FormattedFields};
use tracing_subscriber::registry::LookupSpan;

/// Formatteur d'évènement de la couche console.
#[derive(Default)]
pub(super) struct FormatConsole {
    horloge: SystemTime,
}

impl<S, N> FormatEvent<S, N> for FormatConsole
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let ansi = writer.has_ansi_escapes();

        // Le message est formaté à part, pour pouvoir en détacher l'icône avant
        // d'écrire quoi que ce soit.
        let mut corps = String::new();
        ctx.field_format()
            .format_fields(Writer::new(&mut corps), event)?;
        let (icone, reste) = separer_icone(&corps);

        // Le contexte de spans passe aussi par un tampon : il faut savoir s'il
        // est vide pour ne pas laisser deux espaces avant le message quand
        // l'évènement est émis hors de tout span (bannière de démarrage).
        // Les couleurs ne dépendent pas du drapeau ANSI de ce tampon mais du
        // style appliqué à l'écriture, d'où le paramètre passé séparément.
        let mut spans = String::new();
        ecrire_contexte_spans(ctx, &mut Writer::new(&mut spans), ansi)?;

        ecrire_horodatage(&self.horloge, &mut writer, ansi)?;
        ecrire_niveau(&mut writer, event.metadata().level(), ansi)?;

        if let Some(icone) = icone {
            write!(writer, " {}", icone)?;
        }

        if spans.is_empty() {
            write!(writer, " ")?;
        } else {
            write!(writer, " {} ", spans)?;
        }

        writeln!(writer, "{}", reste)
    }
}

/// Écrit l'horodatage, atténué comme le fait le formatteur par défaut.
fn ecrire_horodatage(horloge: &SystemTime, writer: &mut Writer<'_>, ansi: bool) -> fmt::Result {
    if ansi {
        write!(writer, "{}", Style::new().dimmed().prefix())?;
        horloge.format_time(writer)?;
        write!(writer, "{}", Style::new().dimmed().suffix())?;
    } else {
        horloge.format_time(writer)?;
    }
    Ok(())
}

/// Écrit le niveau sur cinq colonnes, dans la couleur habituelle de chacun.
fn ecrire_niveau(writer: &mut Writer<'_>, niveau: &Level, ansi: bool) -> fmt::Result {
    let etiquette = format!("{:>5}", niveau.as_str());
    if !ansi {
        return write!(writer, " {}", etiquette);
    }

    let couleur = match *niveau {
        Level::TRACE => Color::Purple,
        Level::DEBUG => Color::Blue,
        Level::INFO => Color::Green,
        Level::WARN => Color::Yellow,
        Level::ERROR => Color::Red,
    };
    write!(writer, " {}", couleur.paint(etiquette))
}

/// Écrit la suite des spans englobants, du plus ancien au plus récent, chacun
/// suivi de deux points comme dans le format par défaut.
fn ecrire_contexte_spans<S, N>(
    ctx: &FmtContext<'_, S, N>,
    writer: &mut Writer<'_>,
    ansi: bool,
) -> fmt::Result
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    let gras = if ansi {
        Style::new().bold()
    } else {
        Style::new()
    };

    ctx.visit_spans(|span| {
        write!(writer, "{}", gras.paint(span.metadata().name()))?;

        // Les champs du span ont été formatés à son ouverture par le
        // `FormatFields` de la couche, qui les a triés (cf. `champs_console`).
        let extensions = span.extensions();
        if let Some(champs) = extensions.get::<FormattedFields<N>>() {
            if !champs.is_empty() {
                write!(writer, "{}{}{}", gras.paint("{"), champs, gras.paint("}"))?;
            }
        }

        write!(writer, "{}", gras.paint(":"))
    })
}

/// Détache l'icône de tête d'un message, si elle existe.
///
/// Le critère : un caractère qui n'est ni de l'ASCII ni alphanumérique. Les
/// pictogrammes en relèvent, y compris ceux formés de plusieurs caractères
/// comme `⚠️`, qui porte un sélecteur de variante. Les lettres accentuées,
/// elles, sont alphanumériques, donc un message commençant par « Échec » n'est
/// pas amputé de son É.
fn separer_icone(message: &str) -> (Option<&str>, &str) {
    let fin_icone = message
        .char_indices()
        .take_while(|(_, c)| !c.is_ascii() && !c.is_alphanumeric())
        .map(|(position, c)| position + c.len_utf8())
        .last();

    match fin_icone {
        Some(fin) => (Some(&message[..fin]), message[fin..].trim_start()),
        None => (None, message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::champs_console::ChampsConsole;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::layer::SubscriberExt;

    /// Journal capturé en mémoire, pour vérifier la ligne rendue.
    #[derive(Clone, Default)]
    struct JournalCapture(Arc<Mutex<Vec<u8>>>);

    struct TamponPartage(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TamponPartage {
        fn write(&mut self, donnees: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("verrou du journal capturé")
                .extend_from_slice(donnees);
            Ok(donnees.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for JournalCapture {
        type Writer = TamponPartage;

        fn make_writer(&'a self) -> Self::Writer {
            TamponPartage(Arc::clone(&self.0))
        }
    }

    /// Émet un évènement avec la couche console réellement configurée et rend la
    /// ligne écrite, sans couleurs pour pouvoir la comparer.
    fn ligne_rendue(dans_un_span: bool) -> String {
        let journal = JournalCapture::default();
        let couche = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .fmt_fields(ChampsConsole)
            .event_format(FormatConsole::default())
            .with_writer(journal.clone());

        tracing::subscriber::with_default(tracing_subscriber::registry().with(couche), || {
            if dans_un_span {
                let span = tracing::info_span!("http", "otel.name" = "GET /v1/models");
                let _entree = span.enter();
                tracing::info!("📚 /v1/models: 6 modèle(s) exposé(s)");
            } else {
                tracing::info!("🚀 llm-proxy v0.4.1");
            }
        });

        let tampon = journal.0.lock().expect("verrou du journal capturé");
        String::from_utf8_lossy(&tampon).to_string()
    }

    /// L'icône doit précéder le contexte de spans, et un seul espace séparer
    /// chaque élément.
    #[test]
    fn l_icone_precede_le_contexte_de_spans() {
        let ligne = ligne_rendue(true);
        assert!(
            ligne.contains("INFO 📚 http{GET /v1/models}: /v1/models: 6 modèle(s) exposé(s)"),
            "ligne inattendue : {}",
            ligne
        );
    }

    /// Hors de tout span, la ligne ne doit pas porter d'espace surnuméraire.
    #[test]
    fn hors_span_l_icone_suit_le_niveau() {
        let ligne = ligne_rendue(false);
        assert!(
            ligne.contains("INFO 🚀 llm-proxy v0.4.1"),
            "ligne inattendue : {}",
            ligne
        );
        assert!(!ligne.contains("🚀  "), "espace en trop : {}", ligne);
    }

    #[test]
    fn une_icone_de_tete_est_detachee() {
        let (icone, reste) = separer_icone("📚 /v1/models: 6 modèle(s) exposé(s)");
        assert_eq!(icone, Some("📚"));
        assert_eq!(reste, "/v1/models: 6 modèle(s) exposé(s)");
    }

    /// `⚠️` s'écrit avec un sélecteur de variante : les deux caractères doivent
    /// partir ensemble, sinon le sélecteur resterait collé au message.
    #[test]
    fn une_icone_a_selecteur_de_variante_reste_entiere() {
        let (icone, reste) = separer_icone("⚠️ Albert 429 [TPM] sur openweight-code-2");
        assert_eq!(icone, Some("⚠\u{fe0f}"));
        assert_eq!(reste, "Albert 429 [TPM] sur openweight-code-2");
    }

    #[test]
    fn un_message_sans_icone_reste_intact() {
        let (icone, reste) = separer_icone("Impossible de charger les fenêtres");
        assert_eq!(icone, None);
        assert_eq!(reste, "Impossible de charger les fenêtres");
    }

    /// Un message qui commence par une majuscule accentuée ne doit pas voir sa
    /// première lettre prise pour une icône.
    #[test]
    fn une_lettre_accentuee_n_est_pas_une_icone() {
        let (icone, reste) = separer_icone("Échec de la lecture du corps");
        assert_eq!(icone, None);
        assert_eq!(reste, "Échec de la lecture du corps");
    }

    /// Les lignes indentées de la bannière de démarrage n'ont pas d'icône et
    /// doivent conserver leur alignement.
    #[test]
    fn une_ligne_indentee_garde_ses_espaces() {
        let (icone, reste) = separer_icone("   Proxy: 127.0.0.1:8080");
        assert_eq!(icone, None);
        assert_eq!(reste, "   Proxy: 127.0.0.1:8080");
    }
}

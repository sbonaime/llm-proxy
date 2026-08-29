//! # Choix des champs affichés dans les logs console
//!
//! Les spans portent des attributs OpenTelemetry (`http.request.method`,
//! `url.path`, `gen_ai.request.model`) pour que les dashboards standards les
//! reconnaissent. Le formatteur console les imprime tous, d'où des préfixes de
//! 133 caractères avant le message :
//!
//! ```text
//! http{otel.name=POST /v1/messages http.request.method=POST url.path=/v1/messages}:albert_send{gen_ai.request.model=openweight-code}: 6 message(s)...
//! ```
//!
//! Or les trois attributs du span `http` disent la même chose. Ce module trie
//! les champs pour la console seule, les spans gardent tout pour l'export
//! OTLP :
//!
//! ```text
//! http{POST /v1/messages}:albert_send{openweight-code}: 6 message(s)...
//! ```
//!
//! La place de l'icône, elle, est l'affaire de [`super::format_console`] : elle
//! est remontée avant ce préfixe, au contact du niveau.

use std::fmt;
use tracing::field::{Field, Visit};
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FormatFields, FormattedFields};

/// Attributs normalisés dont la valeur reste affichée en console, sans son nom.
///
/// `otel.name` porte la méthode et le chemin de la requête, `gen_ai.request.model`
/// le modèle réellement demandé à Albert : deux informations qui servent à relier
/// une ligne de log à la requête qui l'a produite.
const CHAMPS_AFFICHES: [&str; 2] = ["otel.name", "gen_ai.request.model"];

/// Sort réservé à un champ à l'affichage.
#[derive(Debug, PartialEq, Eq)]
enum Affichage {
    /// Valeur seule, sans nom : le message d'un événement et les attributs de
    /// `CHAMPS_AFFICHES`, dont le nom n'apprendrait rien au lecteur.
    ValeurSeule,
    /// Forme habituelle `nom=valeur`, pour les champs écrits à la main dans le
    /// code du proxy.
    NomEtValeur,
    /// Champ passé sous silence : un attribut normalisé destiné à l'export.
    Masque,
}

/// Décide du sort d'un champ d'après son nom.
///
/// Le critère du point sépare les deux publics sans liste à maintenir : les
/// conventions sémantiques OpenTelemetry nomment leurs attributs par segments
/// pointés (`http.request.method`), là où un champ écrit à la main dans un
/// `tracing::info!` est un identifiant Rust, donc sans point. Un futur
/// `tracing::warn!(modele = %m, "...")` reste ainsi visible sans qu'on ait
/// pensé à l'inscrire ici.
fn affichage_du_champ(nom: &str) -> Affichage {
    if nom == "message" || CHAMPS_AFFICHES.contains(&nom) {
        Affichage::ValeurSeule
    } else if nom.contains('.') {
        Affichage::Masque
    } else {
        Affichage::NomEtValeur
    }
}

/// Écrit une valeur en neutralisant ses caractères de contrôle.
///
/// Le visiteur par défaut de `tracing-subscriber` échappe ces caractères pour
/// qu'un texte venu de l'amont ne puisse pas injecter de séquence ANSI dans le
/// terminal. Le proxy journalise des corps d'erreur d'Albert et des noms de
/// modèles choisis par le client, donc cette précaution est reprise ici. Son
/// échappeur étant privé, il est réimplémenté avec `escape_debug`.
fn ecrire_valeur_echappee(writer: &mut Writer<'_>, valeur: &dyn fmt::Debug) -> fmt::Result {
    let brut = format!("{:?}", valeur);
    for caractere in brut.chars() {
        if caractere.is_control() {
            write!(writer, "{}", caractere.escape_debug())?;
        } else {
            write!(writer, "{}", caractere)?;
        }
    }
    Ok(())
}

/// Formatteur de champs de la couche console.
///
/// À poser sur la couche `fmt` via `.fmt_fields(ChampsConsole)`. Il est
/// consulté pour les champs d'un événement comme pour les attributs d'un span,
/// puisque la couche formate ces derniers à l'ouverture du span et mémorise le
/// texte obtenu pour le préfixe.
pub(super) struct ChampsConsole;

impl<'writer> FormatFields<'writer> for ChampsConsole {
    fn format_fields<R: RecordFields>(&self, writer: Writer<'writer>, fields: R) -> fmt::Result {
        let mut visiteur = VisiteurConsole {
            writer,
            vide: true,
            resultat: Ok(()),
        };
        fields.record(&mut visiteur);
        visiteur.resultat
    }

    /// Ajoute les champs renseignés après l'ouverture du span.
    ///
    /// L'implémentation par défaut pose une espace avant d'écrire, même quand
    /// tout ce qu'elle ajoute est masqué. Le statut HTTP étant renseigné par
    /// `on_response`, le préfixe finissait par `completions  }`.
    fn add_fields(
        &self,
        actuels: &mut FormattedFields<Self>,
        champs: &tracing::span::Record<'_>,
    ) -> fmt::Result {
        let mut ajout = String::new();
        self.format_fields(Writer::new(&mut ajout), champs)?;
        if ajout.is_empty() {
            return Ok(());
        }

        if !actuels.fields.is_empty() {
            actuels.fields.push(' ');
        }
        actuels.fields.push_str(&ajout);
        Ok(())
    }
}

/// Visiteur appliquant [`affichage_du_champ`] à chaque champ rencontré.
struct VisiteurConsole<'a> {
    writer: Writer<'a>,
    /// Faux dès qu'un champ a été écrit, pour savoir s'il faut un séparateur.
    vide: bool,
    /// Première erreur d'écriture rencontrée, renvoyée à la fin.
    resultat: fmt::Result,
}

impl VisiteurConsole<'_> {
    /// Écrit un champ selon son sort, ou ne fait rien s'il est masqué.
    fn ecrire(&mut self, nom: &str, valeur: &dyn fmt::Debug) {
        let affichage = affichage_du_champ(nom);
        if affichage == Affichage::Masque {
            return;
        }

        // Les champs sont séparés par une espace, sans espace en tête.
        if !self.vide {
            self.resultat = write!(self.writer, " ");
            if self.resultat.is_err() {
                return;
            }
        }
        self.vide = false;

        if affichage == Affichage::NomEtValeur {
            self.resultat = write!(self.writer, "{}=", nom);
            if self.resultat.is_err() {
                return;
            }
        }

        self.resultat = ecrire_valeur_echappee(&mut self.writer, valeur);
    }
}

impl Visit for VisiteurConsole<'_> {
    // Les autres `record_*` du trait retombent par défaut sur `record_debug`,
    // il n'y a donc que deux méthodes à écrire : celle-ci et le cas des
    // chaînes, qu'on affiche sans les guillemets du `Debug`.
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if self.resultat.is_err() {
            return;
        }
        self.ecrire(field.name(), value);
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if self.resultat.is_err() {
            return;
        }
        self.ecrire(field.name(), &format_args!("{}", value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::fmt::format::FmtSpan;
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn le_message_s_affiche_sans_son_nom() {
        assert_eq!(affichage_du_champ("message"), Affichage::ValeurSeule);
    }

    #[test]
    fn les_champs_retenus_s_affichent_sans_leur_nom() {
        assert_eq!(affichage_du_champ("otel.name"), Affichage::ValeurSeule);
        assert_eq!(
            affichage_du_champ("gen_ai.request.model"),
            Affichage::ValeurSeule
        );
    }

    #[test]
    fn les_autres_attributs_normalises_sont_masques() {
        assert_eq!(affichage_du_champ("url.path"), Affichage::Masque);
        assert_eq!(affichage_du_champ("http.request.method"), Affichage::Masque);
        assert_eq!(
            affichage_du_champ("http.response.status_code"),
            Affichage::Masque
        );
    }

    /// Un champ écrit à la main dans le code du proxy ne doit pas disparaître
    /// parce qu'il n'est pas inscrit dans `CHAMPS_AFFICHES`.
    #[test]
    fn un_champ_sans_point_garde_son_nom() {
        assert_eq!(affichage_du_champ("modele"), Affichage::NomEtValeur);
        assert_eq!(affichage_du_champ("tentative"), Affichage::NomEtValeur);
    }

    /// Journal capturé en mémoire, pour vérifier le rendu complet d'une ligne.
    #[derive(Clone, Default)]
    struct JournalCapture(Arc<Mutex<Vec<u8>>>);

    impl JournalCapture {
        fn texte(&self) -> String {
            let tampon = self.0.lock().expect("verrou du journal capturé");
            String::from_utf8_lossy(&tampon).to_string()
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for JournalCapture {
        type Writer = TamponPartage;

        fn make_writer(&'a self) -> Self::Writer {
            TamponPartage(Arc::clone(&self.0))
        }
    }

    struct TamponPartage(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TamponPartage {
        fn write(&mut self, donnees: &[u8]) -> std::io::Result<usize> {
            let mut tampon = self.0.lock().expect("verrou du journal capturé");
            tampon.extend_from_slice(donnees);
            Ok(donnees.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Émet un événement dans un span imitant celui de `http::build_router`,
    /// avec la couche console réellement configurée, et renvoie la ligne écrite.
    fn ligne_de_log() -> String {
        let journal = JournalCapture::default();
        let couche = tracing_subscriber::fmt::layer()
            .with_target(false)
            .with_level(true)
            .with_ansi(false)
            .without_time()
            .with_span_events(FmtSpan::NONE)
            .fmt_fields(ChampsConsole)
            .with_writer(journal.clone());

        let subscriber = tracing_subscriber::registry().with(couche);
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(
                "http",
                "otel.name" = "POST /v1/messages",
                "http.request.method" = "POST",
                "url.path" = "/v1/messages",
            );
            let _entree = span.enter();
            let span_albert =
                tracing::info_span!("albert_send", "gen_ai.request.model" = "openweight-code");
            let _entree_albert = span_albert.enter();
            tracing::info!("6 message(s) système fusionné(s)");
        });

        journal.texte()
    }

    #[test]
    fn le_prefixe_ne_garde_que_les_champs_retenus() {
        let ligne = ligne_de_log();
        assert!(
            ligne.contains("http{POST /v1/messages}:albert_send{openweight-code}:"),
            "préfixe inattendu : {}",
            ligne
        );
        assert!(ligne.contains("6 message(s) système fusionné(s)"));
    }

    /// Le statut HTTP est renseigné après coup et reste masqué. Sans notre
    /// `add_fields`, chaque enregistrement laissait une espace : le préfixe
    /// s'affichait "completions  }".
    #[test]
    fn un_champ_masque_renseigne_apres_coup_ne_laisse_pas_d_espace() {
        let journal = JournalCapture::default();
        let couche = tracing_subscriber::fmt::layer()
            .with_target(false)
            .with_level(true)
            .with_ansi(false)
            .without_time()
            .with_span_events(FmtSpan::NONE)
            .fmt_fields(ChampsConsole)
            .with_writer(journal.clone());

        let subscriber = tracing_subscriber::registry().with(couche);
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(
                "http",
                "otel.name" = "POST /v1/messages",
                "http.response.status_code" = tracing::field::Empty,
            );
            let _entree = span.enter();
            span.record("http.response.status_code", 200);
            span.record("http.response.status_code", 200);
            tracing::info!("réponse envoyée");
        });

        let ligne = journal.texte();
        assert!(
            ligne.contains("http{POST /v1/messages}"),
            "préfixe inattendu : {}",
            ligne
        );
    }

    #[test]
    fn le_prefixe_ne_contient_plus_les_attributs_d_export() {
        let ligne = ligne_de_log();
        assert!(!ligne.contains("url.path"), "ligne : {}", ligne);
        assert!(!ligne.contains("http.request.method"), "ligne : {}", ligne);
        assert!(!ligne.contains("otel.name"), "ligne : {}", ligne);
    }

    /// Une séquence ANSI venue de l'amont ne doit pas atteindre le terminal
    /// telle quelle.
    #[test]
    fn les_caracteres_de_controle_sont_echappes() {
        let mut sortie = String::new();
        let mut writer = Writer::new(&mut sortie);
        ecrire_valeur_echappee(&mut writer, &format_args!("avant\u{1b}[31mapres"))
            .expect("écriture en mémoire");
        assert_eq!(sortie, "avant\\u{1b}[31mapres");
    }
}

//! # Du refus d'Albert à la décision du proxy
//!
//! Rassemble ce qui transforme une réponse refusée en décision : attendre et
//! réessayer ou abandonner en remontant au client un statut qu'il comprenne.
//! La boucle d'envoi, elle, vit dans [`super`].

use super::super::classify::{
    classify_429, delai_panne_amont, delai_saturation, extract_detail, LimitKind, RetryDecision,
    MAX_RETRIES,
};
use super::super::throttle::{
    format_duration_human, ThrottleState, RECENT_429_BACKOFF_OFFSET, RECENT_429_WINDOW,
};
use super::SuiviModele;
use crate::utils::format_body_preview;
use anyhow::Result;

/// Longueur maximale (en caractères) du corps d'erreur amont repris dans le
/// message d'erreur du proxy.
///
/// Albert renvoie ses erreurs de validation en y réinjectant la requête
/// entière : sans troncature, une seule ligne de log pèse des dizaines de
/// kilo-octets et noie le motif réel du refus. Cette borne garde le motif, qui
/// vient en tête du corps et coupe le reste. Le corps complet reste accessible
/// en `RUST_LOG=trace`.
pub(super) const APERCU_ERREUR_MAX_CHARS: usize = 400;

/// Construit l'erreur du refus local dû à un cooldown en cours.
///
/// Le client reçoit un 429 avec le temps restant en `Retry-After`, pour qu'il
/// attende plutôt que de voir un 500 opaque. Le refus est marqué terminal : le
/// proxy sait déjà que le modèle est indisponible pour la durée annoncée, une
/// relance immédiate du client se heurterait au même cooldown.
pub(super) fn refus_par_cooldown(model: &str, restant: std::time::Duration) -> anyhow::Error {
    let pretty = format_duration_human(restant);
    tracing::warn!(
        "🛑 Modèle {} en cooldown pour encore {}, requête refusée localement",
        model,
        pretty
    );

    anyhow::Error::new(crate::backend::StatusHint::finalise(
        429,
        Some(restant.as_secs().to_string()),
    ))
    .context(format!(
        "Modèle Albert {} en cooldown ({} restantes), quota long-terme ou \
         saturation persistante détectée",
        model, pretty
    ))
}

/// Décale l'indice de départ du backoff si ce modèle vient d'essuyer un 429.
pub(super) fn decalage_backoff(model: &str, throttle: &ThrottleState) -> u32 {
    if !throttle.was_recently_throttled(model) {
        return 0;
    }

    tracing::info!(
        "⏱  429 récent (<{}s) sur {}, backoff initial décalé de +{}",
        RECENT_429_WINDOW.as_secs(),
        model,
        RECENT_429_BACKOFF_OFFSET
    );
    RECENT_429_BACKOFF_OFFSET
}

/// L'en-tête `Retry-After` d'une réponse, s'il est lisible.
pub(super) fn lire_retry_after(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get("Retry-After")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Classe un 429 reçu et applique la décision : attente puis `Ok(())`, ou
/// abandon en renvoyant l'erreur à remonter au client.
pub(super) async fn traiter_429(
    response: reqwest::Response,
    attempt: u32,
    backoff_offset: u32,
    suivi: SuiviModele<'_>,
) -> Result<()> {
    let retry_after = lire_retry_after(&response);
    let body = response.text().await.unwrap_or_default();

    // Le corps est rendu ici et nulle part ailleurs : une reprise réussie le
    // perd et le plafond qu'il cite ne s'apprenait donc jamais.
    let sans_espoir = (suivi.sur_refus)(&body);

    let (decision, kind) = classify_429(retry_after.as_deref(), &body, attempt + backoff_offset);

    // Le type de limite est ce qui commande la conduite : un TPM se résorbe en
    // une minute, un TPD signifie que la journée est finie.
    suivi.metriques.enregistrer_refus_429(kind.etiquette());
    // La disponibilité compte les requêtes gênées, pas les tours de reprise.
    if attempt == 1 {
        suivi.metriques.enregistrer_requete_refusee(suivi.model);
    }
    let detail = extract_detail(&body).unwrap_or_else(|| body.trim().to_string());

    // Plus grosse que le quota d'une minute : chaque reprise brûlerait la
    // fenêtre sans plus de chance d'aboutir.
    if sans_espoir {
        tracing::warn!(
            "🚫 {} : requête plus grosse que le quota d'une minute, refusée sans reprise",
            suivi.model
        );
        return Err(
            anyhow::Error::new(crate::backend::StatusHint::finalise(400, None)).context(format!(
                "Requête estimée au-dessus du quota d'une minute, refusée par Albert ({}). \
                 Réduire le contexte envoyé.",
                detail
            )),
        );
    }

    let refus = Refus429 {
        kind,
        attempt,
        detail: &detail,
        body: &body,
        retry_after: retry_after.as_deref(),
        model: suivi.model,
    };

    handle_429_decision(decision, &refus, suivi).await
}

/// Attend le délai dû à une panne d'Albert, puis rend la main pour réessayer.
///
/// Ne rend jamais d'erreur : la reprise sur panne ne s'arrête pas d'elle-même.
/// Seul le retour d'Albert ou le client qui raccroche sort de la boucle.
pub(super) async fn traiter_panne_amont(
    statut: reqwest::StatusCode,
    corps: &str,
    attempt: u32,
    suivi: SuiviModele<'_>,
) {
    let delai = delai_panne_amont(attempt, suivi.intervalle_panne);

    // Le 503 d'Albert porte un `detail` lisible ; le 502 vient de nginx et sert
    // une page HTML, dont l'aperçu tronqué nomme au moins le frontal.
    let motif = extract_detail(corps)
        .unwrap_or_else(|| format_body_preview(corps, APERCU_ERREUR_MAX_CHARS));

    suivi
        .sante
        .noter_panne(suivi.model, statut.as_u16(), &motif);
    // Même règle que pour les 429 : une requête contrariée, pas un tour.
    if attempt == 1 {
        suivi.metriques.enregistrer_requete_en_panne(suivi.model);
    }

    // Le motif n'est cité qu'une fois : les tours suivants n'apprennent rien
    // de plus et noieraient le journal.
    if attempt == 1 {
        tracing::warn!(
            "🔌 Albert indisponible ({}) sur {}, \"{}\" → reprise dans {}s",
            statut,
            suivi.model,
            motif,
            delai.as_secs()
        );
    } else {
        tracing::warn!(
            "🔌 Albert toujours indisponible ({}) sur {}, tentative {} → reprise dans {}s",
            statut,
            suivi.model,
            attempt,
            delai.as_secs()
        );
    }

    let _garde = (suivi.retenir_panne)(delai);
    tokio::time::sleep(delai).await;
}

/// Attend avant de réessayer un modèle saturé, sans noter de panne.
pub(super) async fn attendre_modele_sature(
    attempt: u32,
    retry_after: Option<&str>,
    suivi: SuiviModele<'_>,
) {
    let delai = delai_saturation(attempt, retry_after, suivi.intervalle_panne);
    tracing::warn!(
        "🔁 {} saturé chez Albert, tentative {} → reprise dans {}s",
        suivi.model,
        attempt,
        delai.as_secs()
    );
    let _garde = (suivi.retenir)(delai);
    tokio::time::sleep(delai).await;
}

/// Construit l'erreur d'un statut amont non traité (4xx hors 429, 5xx).
///
/// Le statut est propagé tel quel pour que le client le voie, au lieu d'un 500
/// générique qui masquerait la nature de la panne.
pub(super) async fn erreur_statut_amont(response: reqwest::Response) -> anyhow::Error {
    let status = response.status();
    let error_text = response.text().await.unwrap_or_else(|e| {
        tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
        "Corps d'erreur illisible".to_string()
    });
    tracing::trace!("Corps d'erreur complet: {}", error_text);

    anyhow::Error::new(crate::backend::StatusHint::new(status.as_u16())).context(format!(
        "Erreur HTTP {} depuis Albert API: {}",
        status,
        format_body_preview(&error_text, APERCU_ERREUR_MAX_CHARS)
    ))
}

/// Tout ce qu'on sait d'un 429 reçu, rassemblé pour la prise de décision.
///
/// Ces six informations voyagent toujours ensemble : les passer une à une
/// donnait une signature de huit paramètres, que Clippy refuse à juste titre.
struct Refus429<'a> {
    /// Type de limite reconnu dans le corps ou l'en-tête (RPM, TPM, RPD, TPD).
    kind: LimitKind,
    /// Numéro de la tentative qui vient d'échouer.
    attempt: u32,
    /// Motif du refus, extrait du champ `detail` du corps.
    detail: &'a str,
    /// Corps brut, repris tronqué dans l'erreur remontée au client.
    body: &'a str,
    /// En-tête `Retry-After` reçu d'Albert, s'il était présent.
    retry_after: Option<&'a str>,
    /// Modèle visé par la requête, clé de l'état de throttling.
    model: &'a str,
}

/// Applique la décision issue de `classify_429` :
/// - retry → log warn + sleep + retour `Ok(())` pour relancer la boucle
/// - abandon limite longue → log + bail
/// - retries épuisés → log + bail
async fn handle_429_decision(
    decision: RetryDecision,
    refus: &Refus429<'_>,
    suivi: SuiviModele<'_>,
) -> Result<()> {
    let throttle = suivi.throttle;
    match decision {
        RetryDecision::RetryAfter(delay) if refus.attempt <= MAX_RETRIES => {
            throttle.record_429(refus.model);

            // La fenêtre de quota sait quand la place se libère, le backoff ne
            // fait que doubler à l'aveugle. Le plus long des deux : repartir
            // avant la réouverture ne ramène qu'un autre 429.
            let sommeil = (suivi.attente)().map_or(delay, |a| a.max(delay));
            // Inscrite au registre du sluicer le temps du sommeil : c'est ce
            // qui la rend visible sur la page d'état.
            let _garde = (suivi.retenir)(sommeil);
            journaliser_attente(refus, sommeil, delay);
            tokio::time::sleep(sommeil).await;
            Ok(())
        }
        RetryDecision::Abandon => {
            throttle.record_abandon(refus.model, &refus.kind);
            tracing::warn!(
                "⚠️ Albert 429 [{}] sur {} tentative {}, \"{}\" → abandon (limite longue)",
                refus.kind,
                refus.model,
                refus.attempt,
                refus.detail
            );
            Err(erreur_429(refus.body, refus.retry_after))
        }
        RetryDecision::RetryAfter(_) => {
            // Retries épuisés : on a fait `MAX_RETRIES` retries après l'appel
            // initial et la réponse reste un 429.
            throttle.record_abandon(refus.model, &refus.kind);
            tracing::warn!(
                "⚠️ Albert 429 [{}] sur {} : {} retries effectués sans succès, \"{}\" → abandon",
                refus.kind,
                refus.model,
                MAX_RETRIES,
                refus.detail
            );
            Err(erreur_429(refus.body, refus.retry_after))
        }
    }
}

/// Annonce l'attente avant la tentative suivante, en citant le backoff quand
/// la fenêtre de quota l'a emporté sur lui.
fn journaliser_attente(
    refus: &Refus429<'_>,
    sommeil: std::time::Duration,
    backoff: std::time::Duration,
) {
    if sommeil > backoff {
        tracing::warn!(
            "⚠️ Albert 429 [{}] sur {} tentative {}/{}, \"{}\" → attente {}s (fenêtre de quota, backoff {}s)",
            refus.kind,
            refus.model,
            refus.attempt,
            MAX_RETRIES,
            refus.detail,
            sommeil.as_secs(),
            backoff.as_secs()
        );
    } else {
        tracing::warn!(
            "⚠️ Albert 429 [{}] sur {} tentative {}/{}, \"{}\" → attente {}s",
            refus.kind,
            refus.model,
            refus.attempt,
            MAX_RETRIES,
            refus.detail,
            sommeil.as_secs()
        );
    }
}

/// Construit l'erreur d'abandon 429, en y attachant le statut à propager au
/// client et l'éventuel `Retry-After` reçu d'Albert.
///
/// L'abandon est terminal par construction : on n'y arrive qu'après avoir
/// épuisé les retries du proxy ou reconnu un quota long-terme.
fn erreur_429(body: &str, retry_after: Option<&str>) -> anyhow::Error {
    anyhow::Error::new(crate::backend::StatusHint::finalise(
        429,
        retry_after.map(str::to_string),
    ))
    .context(format!(
        "Erreur HTTP 429 depuis Albert API: {}",
        format_body_preview(body, APERCU_ERREUR_MAX_CHARS)
    ))
}

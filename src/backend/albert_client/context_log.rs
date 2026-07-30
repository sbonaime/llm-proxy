//! Journalisation de l'usage du contexte et du coût de la génération.

use crate::models::openai::ChatCompletionResponse;
use std::time::Duration;

/// Seuil (en %) d'occupation du contexte au-delà duquel le log passe en `WARN`.
const CONTEXT_WARN_PERCENT: u32 = 85;

/// Durée en dessous de laquelle le débit de sortie n'est pas affiché.
///
/// Sur un appel très court, le rapport jetons/seconde est dominé par la latence
/// réseau et le temps de mise en file côté Albert : il n'apprend rien du modèle.
const DUREE_MIN_DEBIT: f64 = 1.0;

/// Construit le message de log d'usage du contexte et indique si le seuil
/// d'alerte (`CONTEXT_WARN_PERCENT`) est atteint.
///
/// - `max = Some(n)` (n > 0) : affiche `prompt / n tokens (P%)` et signale un
///   dépassement du seuil.
/// - `max = None` ou `0` : fenêtre inconnue, affiche seulement le nombre de
///   tokens, sans pourcentage et sans alerte.
pub(super) fn context_usage_message(
    model: &str,
    prompt_tokens: u32,
    max: Option<u32>,
) -> (String, bool) {
    match max {
        Some(max) if max > 0 => {
            let pct = (prompt_tokens as u64 * 100 / max as u64) as u32;
            (
                format!(
                    "📊 Contexte {} : {} / {} tokens ({}%)",
                    model, prompt_tokens, max, pct
                ),
                pct >= CONTEXT_WARN_PERCENT,
            )
        }
        _ => (
            format!(
                "📊 Contexte {} : {} tokens (fenêtre inconnue)",
                model, prompt_tokens
            ),
            false,
        ),
    }
}

/// Construit le résumé du coût de la génération : temps d'attente et jetons
/// produits.
///
/// Le proxy interroge Albert sans streaming, puisqu'il lui faut la réponse
/// entière pour corriger les appels d'outils. Le délai avant le premier
/// caractère visible par le client est donc égal à la durée de la génération
/// complète, ce que ce résumé rend mesurable : sans lui, il faut soustraire des
/// horodatages de journal pour savoir si une attente venait d'Albert.
///
/// La durée est celle de l'appel HTTP dans son ensemble, réessais et backoff
/// compris. Un appel qui a essuyé des 429 paraît donc long ici, mais les
/// avertissements de la couche retry en détaillent alors la cause.
///
/// # Arguments
///
/// * `contient_appel_outil` - Vrai si la réponse porte au moins un `tool_calls`.
///   Albert annonce alors `completion_tokens: 0`, vérifié le 2026-07-30 sur un
///   appel dont les arguments étaient pourtant complets. Afficher ce zéro tel
///   quel laisserait croire à une réponse vide, donc à un défaut du proxy :
///   dans ce cas la ligne nomme la cause au lieu de donner un compte faux.
pub(super) fn generation_summary(
    duree: Duration,
    completion_tokens: u32,
    contient_appel_outil: bool,
) -> String {
    let secondes = duree.as_secs_f64();

    if completion_tokens == 0 && contient_appel_outil {
        return format!(
            "réponse en {:.1} s (appel d'outil, jetons de sortie non comptés par Albert)",
            secondes
        );
    }

    let mut resume = format!(
        "réponse en {:.1} s pour {} jeton(s)",
        secondes, completion_tokens
    );

    if secondes >= DUREE_MIN_DEBIT && completion_tokens > 0 {
        let debit = completion_tokens as f64 / secondes;
        resume.push_str(&format!(", {:.0} jeton(s)/s", debit));
    }

    resume
}

/// Journalise l'usage du contexte et le coût de la génération.
///
/// Le compte de jetons d'entrée vient d'Albert (`usage.prompt_tokens`), et
/// rapporté à la fenêtre du modèle il donne le pourcentage consommé, qui
/// passe en `WARN` au-delà du seuil pour signaler qu'une compaction approche.
/// La même ligne porte la durée de l'appel et les jetons de sortie, pour
/// qu'une attente longue se lise sans recouper le journal.
pub(super) fn journaliser_cout(
    modele_demande: &str,
    reponse: &ChatCompletionResponse,
    duree_appel: Duration,
    fenetre: Option<u32>,
) {
    let Some(usage) = reponse.usage.as_ref() else {
        // Albert n'a pas renvoyé de bloc `usage`. Le temps d'attente reste
        // l'information la plus utile du journal, on ne le perd pas.
        tracing::info!(
            "📊 Contexte {} : usage absent de la réponse -- réponse en {:.1} s",
            modele_demande,
            duree_appel.as_secs_f64()
        );
        return;
    };

    // Albert ne compte pas les jetons d'un appel d'outil : le résumé a besoin
    // de le savoir pour ne pas annoncer une réponse vide.
    let contient_appel_outil = reponse.choices.iter().any(|choix| {
        choix
            .message
            .tool_calls
            .as_ref()
            .is_some_and(|appels| !appels.is_empty())
    });

    let (message, depasse_seuil) =
        context_usage_message(modele_demande, usage.prompt_tokens, fenetre);
    let generation = generation_summary(duree_appel, usage.completion_tokens, contient_appel_outil);

    if depasse_seuil {
        tracing::warn!(
            "{} -- {} -- proche de la limite, pensez à /compact ou /new",
            message,
            generation
        );
    } else {
        tracing::info!("{} -- {}", message, generation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_resume_donne_la_duree_et_les_jetons() {
        let resume = generation_summary(Duration::from_millis(56_200), 912, false);
        assert!(resume.contains("56.2 s"), "reçu : {}", resume);
        assert!(resume.contains("912 jeton(s)"), "reçu : {}", resume);
    }

    #[test]
    fn le_debit_est_calcule_au_dela_d_une_seconde() {
        let resume = generation_summary(Duration::from_secs(10), 160, false);
        assert!(resume.contains("16 jeton(s)/s"), "reçu : {}", resume);
    }

    /// En dessous d'une seconde, le débit mesurerait surtout la latence réseau.
    #[test]
    fn le_debit_est_omis_sur_un_appel_court() {
        let resume = generation_summary(Duration::from_millis(300), 12, false);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Une réponse sans jeton de sortie (contenu vide, refus) ne doit pas
    /// produire un débit nul trompeur.
    #[test]
    fn le_debit_est_omis_sans_jeton_de_sortie() {
        let resume = generation_summary(Duration::from_secs(5), 0, false);
        assert!(resume.contains("0 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Albert annonce `completion_tokens: 0` sur un appel d'outil : la ligne doit
    /// nommer la cause plutôt que d'afficher un compte qu'on sait faux.
    #[test]
    fn un_appel_d_outil_ne_montre_pas_zero_jeton() {
        let resume = generation_summary(Duration::from_secs(1), 0, true);
        assert!(resume.contains("appel d'outil"), "reçu : {}", resume);
        assert!(!resume.contains("0 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Un appel d'outil dont Albert compte tout de même les jetons doit garder
    /// l'affichage habituel : le cas particulier ne vise que le compte à zéro.
    #[test]
    fn un_appel_d_outil_compte_garde_l_affichage_habituel() {
        let resume = generation_summary(Duration::from_secs(2), 40, true);
        assert!(resume.contains("40 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("appel d'outil"), "reçu : {}", resume);
    }

    #[test]
    fn sous_le_seuil() {
        let (msg, over) = context_usage_message("openweight-code", 131072, Some(262144));
        assert!(msg.contains("openweight-code"));
        assert!(msg.contains("131072 / 262144"));
        assert!(msg.contains("(50%)"));
        assert!(!over);
    }

    #[test]
    fn au_dessus_du_seuil() {
        // 230145 / 262144 = 87 % >= 85 %
        let (msg, over) = context_usage_message("openweight-code", 230145, Some(262144));
        assert!(msg.contains("(87%)"));
        assert!(over);
    }

    #[test]
    fn pile_au_seuil() {
        // 85 % exactement doit déclencher l'alerte.
        let (_msg, over) = context_usage_message("m", 85, Some(100));
        assert!(over);
    }

    #[test]
    fn fenetre_inconnue() {
        let (msg, over) = context_usage_message("openweight-audio", 1000, None);
        assert!(msg.contains("fenêtre inconnue"));
        assert!(!msg.contains('%'));
        assert!(!over);
    }

    #[test]
    fn max_zero_traite_comme_inconnu() {
        // Un max à 0 ne doit pas provoquer de division par zéro.
        let (msg, over) = context_usage_message("m", 10, Some(0));
        assert!(msg.contains("fenêtre inconnue"));
        assert!(!over);
    }
}

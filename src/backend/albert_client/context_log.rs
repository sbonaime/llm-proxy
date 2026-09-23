//! Journalisation de l'usage du contexte et du coût de la génération.

use crate::models::openai::{ChatCompletionResponse, MessageContent};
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

/// Caractères produits par la réponse, tous champs de sortie confondus.
///
/// Tient lieu de mesure quand Albert ne compte pas les jetons de sortie, ce
/// qu'il fait sur tout appel d'outil : sans cela une réponse qui rampe et une
/// réponse instantanée se lisent pareil. Le raisonnement compte, un modèle qui
/// réfléchit vingt secondes n'étant pas muet, et les arguments d'outil aussi,
/// qui sont l'essentiel de ce qu'il a écrit sur ces tours.
///
/// Des caractères ne sont pas des jetons et aucun ratio n'est appliqué : cette
/// mesure se compare d'un tour à l'autre du même modèle, jamais d'un modèle à
/// l'autre ni à un compte de jetons.
pub(super) fn caracteres_produits(reponse: &ChatCompletionResponse) -> u64 {
    let total: usize = reponse
        .choices
        .iter()
        .map(|choix| {
            let message = &choix.message;
            let contenu = match &message.content {
                Some(MessageContent::Text(texte)) => longueur(texte),
                Some(MessageContent::Parts(parties)) => parties
                    .iter()
                    .filter_map(|partie| partie.text.as_deref())
                    .map(longueur)
                    .sum(),
                None => 0,
            };
            let outils: usize = message
                .tool_calls
                .iter()
                .flatten()
                .map(|appel| longueur(&appel.function.name) + longueur(&appel.function.arguments))
                .sum();
            contenu + champ(&message.reasoning) + champ(&message.reasoning_content) + outils
        })
        .sum();
    total as u64
}

/// Caractères d'un texte, et non octets : un accent n'en vaut pas deux.
fn longueur(texte: &str) -> usize {
    texte.chars().count()
}

/// Caractères d'un champ absent la moitié du temps.
fn champ(texte: &Option<String>) -> usize {
    texte.as_deref().map_or(0, longueur)
}

/// Résumé de la génération : durée, jetons produits, attente de quota.
///
/// `duree` exclut l'attente de quota, mais pas les reprises après un 429.
///
/// `contient_appel_outil` évite un compte faux : sur un `tool_calls`, Albert
/// annonce `completion_tokens: 0`, vérifié le 2026-07-30 sur des arguments
/// pourtant complets. La ligne nomme alors la cause au lieu d'afficher zéro.
pub(super) fn generation_summary(
    duree: Duration,
    attente: Duration,
    completion_tokens: u32,
    contient_appel_outil: bool,
    caracteres: u64,
) -> String {
    let secondes = duree.as_secs_f64();

    let mut resume = if completion_tokens == 0 && contient_appel_outil {
        let mut resume = format!("réponse en {:.1} s", secondes);
        // Les caractères produits disent au moins si le modèle avançait.
        if caracteres > 0 {
            resume.push_str(&format!(" pour {} caractère(s)", caracteres));
            if secondes >= DUREE_MIN_DEBIT {
                resume.push_str(&format!(
                    ", environ {:.0} caractère(s)/s",
                    caracteres as f64 / secondes
                ));
            }
        }
        resume.push_str(" (appel d'outil, jetons de sortie non comptés par Albert)");
        resume
    } else {
        let mut resume = format!(
            "réponse en {:.1} s pour {} jeton(s)",
            secondes, completion_tokens
        );
        if secondes >= DUREE_MIN_DEBIT && completion_tokens > 0 {
            let debit = completion_tokens as f64 / secondes;
            resume.push_str(&format!(", {:.0} jeton(s)/s", debit));
        }
        resume
    };

    resume.push_str(&suffixe_attente(attente));
    resume
}

/// `", après 46.8 s d'attente de quota"`, vide si le portillon n'a pas retenu
/// la requête.
fn suffixe_attente(attente: Duration) -> String {
    if attente.is_zero() {
        return String::new();
    }
    format!(", après {:.1} s d'attente de quota", attente.as_secs_f64())
}

/// Journalise l'usage du contexte et le coût de la génération.
///
/// Le compte de jetons d'entrée vient d'Albert (`usage.prompt_tokens`), et
/// rapporté à la fenêtre du modèle il donne le pourcentage consommé, qui
/// passe en `WARN` au-delà du seuil pour signaler qu'une compaction approche.
/// La même ligne porte la durée de génération, les jetons de sortie et
/// l'attente de quota, pour qu'une réponse lente se lise sans recouper le
/// journal.
pub(super) fn journaliser_cout(
    modele_demande: &str,
    reponse: &ChatCompletionResponse,
    duree_generation: Duration,
    attente: Duration,
    fenetre: Option<u32>,
) {
    let Some(usage) = reponse.usage.as_ref() else {
        // Albert n'a pas renvoyé de bloc `usage`. Le temps d'attente reste
        // l'information la plus utile du journal, on ne le perd pas.
        tracing::info!(
            "📊 Contexte {} : usage absent de la réponse, réponse en {:.1} s{}",
            modele_demande,
            duree_generation.as_secs_f64(),
            suffixe_attente(attente)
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
    let generation = generation_summary(
        duree_generation,
        attente,
        usage.completion_tokens,
        contient_appel_outil,
        caracteres_produits(reponse),
    );

    if depasse_seuil {
        tracing::warn!(
            "{} · {} · proche de la limite, pensez à /compact ou /new",
            message,
            generation
        );
    } else {
        tracing::info!("{} · {}", message, generation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_resume_donne_la_duree_et_les_jetons() {
        let resume =
            generation_summary(Duration::from_millis(56_200), Duration::ZERO, 912, false, 0);
        assert!(resume.contains("56.2 s"), "reçu : {}", resume);
        assert!(resume.contains("912 jeton(s)"), "reçu : {}", resume);
    }

    #[test]
    fn le_debit_est_calcule_au_dela_d_une_seconde() {
        let resume = generation_summary(Duration::from_secs(10), Duration::ZERO, 160, false, 0);
        assert!(resume.contains("16 jeton(s)/s"), "reçu : {}", resume);
    }

    /// En dessous d'une seconde, le débit mesurerait surtout la latence réseau.
    #[test]
    fn le_debit_est_omis_sur_un_appel_court() {
        let resume = generation_summary(Duration::from_millis(300), Duration::ZERO, 12, false, 0);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Une réponse sans jeton de sortie (contenu vide, refus) ne doit pas
    /// produire un débit nul trompeur.
    #[test]
    fn le_debit_est_omis_sans_jeton_de_sortie() {
        let resume = generation_summary(Duration::from_secs(5), Duration::ZERO, 0, false, 0);
        assert!(resume.contains("0 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Albert annonce `completion_tokens: 0` sur un appel d'outil : la ligne doit
    /// nommer la cause plutôt que d'afficher un compte qu'on sait faux.
    #[test]
    fn un_appel_d_outil_ne_montre_pas_zero_jeton() {
        let resume = generation_summary(Duration::from_secs(1), Duration::ZERO, 0, true, 0);
        assert!(resume.contains("appel d'outil"), "reçu : {}", resume);
        assert!(!resume.contains("0 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
    }

    /// Le cas de deepseek à 2 jetons/s du 2026-09-23 : sur un tour d'outil,
    /// seuls les caractères disent que le modèle rampait.
    #[test]
    fn un_appel_d_outil_montre_le_debit_en_caracteres() {
        let resume = generation_summary(Duration::from_secs(6), Duration::ZERO, 0, true, 412);
        assert!(resume.contains("412 caractère(s)"), "reçu : {}", resume);
        assert!(
            resume.contains("environ 69 caractère(s)/s"),
            "reçu : {}",
            resume
        );
        assert!(resume.contains("appel d'outil"), "reçu : {}", resume);
        assert!(!resume.contains("jeton(s)/s"), "reçu : {}", resume);
    }

    /// Sans caractère produit, la ligne reste celle d'avant : rien à dire.
    #[test]
    fn un_appel_d_outil_sans_caractere_ne_montre_aucun_debit() {
        let resume = generation_summary(Duration::from_secs(6), Duration::ZERO, 0, true, 0);
        assert!(resume.contains("appel d'outil"), "reçu : {}", resume);
        assert!(!resume.contains("/s"), "reçu : {}", resume);
        assert!(!resume.contains("caractère"), "reçu : {}", resume);
    }

    /// Un appel d'outil dont Albert compte tout de même les jetons doit garder
    /// l'affichage habituel : le cas particulier ne vise que le compte à zéro.
    #[test]
    fn un_appel_d_outil_compte_garde_l_affichage_habituel() {
        let resume = generation_summary(Duration::from_secs(2), Duration::ZERO, 40, true, 0);
        assert!(resume.contains("40 jeton(s)"), "reçu : {}", resume);
        assert!(!resume.contains("appel d'outil"), "reçu : {}", resume);
    }

    /// Cas du 2026-09-11 : avec l'attente comptée, le débit affichait 21.
    #[test]
    fn l_attente_de_quota_est_affichee_a_part_du_debit() {
        let resume = generation_summary(
            Duration::from_secs(7),
            Duration::from_millis(46_800),
            1111,
            false,
            0,
        );
        assert!(resume.contains("159 jeton(s)/s"), "reçu : {}", resume);
        assert!(
            resume.contains("après 46.8 s d'attente de quota"),
            "reçu : {}",
            resume
        );
    }

    #[test]
    fn sans_attente_la_ligne_ne_parle_pas_de_quota() {
        let resume = generation_summary(Duration::from_secs(7), Duration::ZERO, 1111, false, 0);
        assert!(!resume.contains("attente"), "reçu : {}", resume);
    }

    #[test]
    fn un_appel_d_outil_garde_l_attente_de_quota() {
        let resume =
            generation_summary(Duration::from_secs(1), Duration::from_secs(12), 0, true, 0);
        assert!(resume.contains("appel d'outil"), "reçu : {}", resume);
        assert!(
            resume.contains("après 12.0 s d'attente de quota"),
            "reçu : {}",
            resume
        );
    }

    /// Le raisonnement et les arguments d'outil comptent : sur un tour d'outil,
    /// ils sont tout ce que le modèle a écrit.
    #[test]
    fn les_caracteres_comptent_le_raisonnement_et_les_arguments() {
        let reponse: ChatCompletionResponse = serde_json::from_value(serde_json::json!({
            "id": "1", "object": "chat.completion", "created": 0, "model": "m",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "abcde",
                    "reasoning_content": "1234",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": { "name": "lire", "arguments": "{\"a\":1}" }
                    }]
                },
                "finish_reason": "tool_calls"
            }]
        }))
        .expect("réponse de test lisible");

        // 5 de contenu, 4 de raisonnement, 4 du nom, 7 des arguments.
        assert_eq!(caracteres_produits(&reponse), 20);
    }

    /// Un accent est un caractère, pas deux octets.
    #[test]
    fn les_accents_comptent_pour_un_caractere() {
        assert_eq!(longueur("été"), 3);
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

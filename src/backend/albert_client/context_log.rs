//! Journalisation de l'usage du contexte.

/// Seuil (en %) d'occupation du contexte au-delà duquel le log passe en `WARN`.
const CONTEXT_WARN_PERCENT: u32 = 85;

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

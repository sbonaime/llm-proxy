//! Ce que les en-têtes `x-ratelimit-*` d'Albert disent de ses plafonds.
//!
//! Depuis sa 0.9.1, Albert joint à chaque réponse, pour les jetons comme pour
//! les requêtes, le plafond de la fenêtre qui a le moins de reste : la minute
//! ou la journée. Le délai avant remise à zéro dit laquelle. Ses refus, eux,
//! ne citent plus de chiffre.

use reqwest::header::HeaderMap;

/// Une fenêtre d'une minute se remet à zéro dans 60 s au plus.
///
/// shortcut: une journée à moins d'une minute de sa remise à zéro passe pour
/// une minute ; la réponse suivante corrige, la journée étant repartie.
const MINUTE_SECS: u64 = 60;

/// Les plafonds lus dans une réponse. Chaque famille donne celui de la minute
/// ou celui de la journée, jamais les deux.
#[derive(Debug, Default, PartialEq)]
pub struct PlafondsLus {
    pub rpm: Option<u64>,
    pub rpd: Option<u64>,
    pub tpm: Option<u64>,
    pub tpd: Option<u64>,
}

/// Lit les plafonds dans les en-têtes d'une réponse d'Albert.
pub fn plafonds_des_entetes(en_tetes: &HeaderMap) -> PlafondsLus {
    let mut lus = PlafondsLus::default();
    if let Some((valeur, minute)) = famille(en_tetes, "requests") {
        if minute {
            lus.rpm = Some(valeur);
        } else {
            lus.rpd = Some(valeur);
        }
    }
    if let Some((valeur, minute)) = famille(en_tetes, "tokens") {
        if minute {
            lus.tpm = Some(valeur);
        } else {
            lus.tpd = Some(valeur);
        }
    }
    lus
}

/// Le plafond d'une famille, avec vrai si c'est celui de la minute.
fn famille(en_tetes: &HeaderMap, famille: &str) -> Option<(u64, bool)> {
    let lire = |nom: String| en_tetes.get(nom)?.to_str().ok().map(str::trim);
    let valeur: u64 = lire(format!("x-ratelimit-limit-{famille}"))?.parse().ok()?;
    let reset = secondes(lire(format!("x-ratelimit-reset-{famille}"))?)?;
    // Un plafond nul bloquerait le modèle : Albert vient pourtant de répondre.
    (valeur > 0).then_some((valeur, reset <= MINUTE_SECS))
}

/// Lit une durée au format d'Albert : "41s", "1m0s", "5h3m2s".
fn secondes(duree: &str) -> Option<u64> {
    let mut total: u64 = 0;
    let mut nombre = String::new();
    for caractere in duree.chars() {
        if caractere.is_ascii_digit() {
            nombre.push(caractere);
            continue;
        }
        let unite = match caractere {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let valeur: u64 = nombre.parse().ok()?;
        total = total.saturating_add(valeur.saturating_mul(unite));
        nombre.clear();
    }
    nombre.is_empty().then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_tetes(paires: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut carte = HeaderMap::new();
        for (nom, valeur) in paires {
            carte.insert(*nom, valeur.parse().expect("valeur d'en-tête"));
        }
        carte
    }

    /// Les en-têtes d'une réponse d'Albert du 2 novembre 2026.
    #[test]
    fn une_reponse_ordinaire_donne_les_plafonds_de_la_minute() {
        let lus = plafonds_des_entetes(&en_tetes(&[
            ("x-ratelimit-limit-requests", "50"),
            ("x-ratelimit-remaining-requests", "49"),
            ("x-ratelimit-reset-requests", "1m0s"),
            ("x-ratelimit-limit-tokens", "246000"),
            ("x-ratelimit-remaining-tokens", "189880"),
            ("x-ratelimit-reset-tokens", "43s"),
        ]));
        assert_eq!(
            lus,
            PlafondsLus {
                rpm: Some(50),
                tpm: Some(246_000),
                ..Default::default()
            }
        );
    }

    /// Journée presque épuisée : son plafond remplace celui de la minute.
    #[test]
    fn une_remise_a_plusieurs_heures_designe_la_journee() {
        let lus = plafonds_des_entetes(&en_tetes(&[
            ("x-ratelimit-limit-tokens", "10000000"),
            ("x-ratelimit-reset-tokens", "5h3m2s"),
        ]));
        assert_eq!(lus.tpd, Some(10_000_000));
        assert_eq!(lus.tpm, None);
    }

    /// Avant la 0.9.1, aucun en-tête : rien n'est lu.
    #[test]
    fn sans_en_tete_rien_n_est_lu() {
        assert_eq!(
            plafonds_des_entetes(&HeaderMap::new()),
            PlafondsLus::default()
        );
    }

    #[test]
    fn les_durees_se_lisent_en_secondes() {
        assert_eq!(secondes("41s"), Some(41));
        assert_eq!(secondes("1m0s"), Some(60));
        assert_eq!(secondes("5h3m2s"), Some(18_182));
        assert_eq!(secondes("12"), None);
        assert_eq!(secondes("3j"), None);
    }
}

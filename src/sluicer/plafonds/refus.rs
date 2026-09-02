//! Ce qu'un refus d'Albert dit de ses propres plafonds.
//!
//! Albert ne documente aucun quota, mais il les cite en toutes lettres quand
//! il refuse. Ce module lit ces phrases ; qui range les valeurs et pour
//! combien de temps est l'affaire de [`super`].

/// Ce qu'Albert écrit avant le chiffre dans un refus de requêtes par minute :
/// `"10 requests per minute exceeded (remaining: 0)."`.
const MOTIF_RPM: &str = " requests per minute";

/// Et dans un refus de jetons : `"246000 input tokens per minute exceeded
/// (remaining: 0)."`. Le libellé nomme bien l'entrée : la sortie ne compte pas
/// (mesure du 2026-08-29).
const MOTIF_TPM: &str = " input tokens per minute";

/// Même forme pour les quotas journaliers. Le RPD suit le RPM mot pour mot.
const MOTIF_RPD: &str = " requests per day";

/// Le TPD n'a pas encore été observé : les deux formes sont essayées, celle du
/// TPM d'abord. À réduire à une seule le jour où un refus en montre une.
const MOTIFS_TPD: [&str; 2] = [" input tokens per day", " tokens per day"];

/// Extrait le plafond de requêtes par minute cité par Albert dans un refus.
pub fn rpm_cite(erreur: &str) -> Option<u32> {
    chiffre_avant(erreur, MOTIF_RPM)
}

/// Extrait le plafond de jetons d'entrée par minute cité par un refus.
pub fn tpm_cite(erreur: &str) -> Option<u64> {
    chiffre_avant(erreur, MOTIF_TPM)
}

/// Extrait le plafond de requêtes par jour cité par un refus.
pub fn rpd_cite(erreur: &str) -> Option<u64> {
    chiffre_avant(erreur, MOTIF_RPD)
}

/// Extrait le plafond de jetons par jour cité par un refus.
pub fn tpd_cite(erreur: &str) -> Option<u64> {
    MOTIFS_TPD
        .iter()
        .find_map(|motif| chiffre_avant(erreur, motif))
}

/// Lit le nombre qui précède `motif` dans le corps d'un refus.
///
/// Le corps a la forme `"10 requests per minute exceeded (remaining: 0)."` : le
/// chiffre précède le motif, on remonte donc depuis celui-ci.
fn chiffre_avant<T: std::str::FromStr + PartialOrd + From<u8>>(
    erreur: &str,
    motif: &str,
) -> Option<T> {
    let avant = erreur.split_once(motif)?.0;
    let chiffres: String = avant
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    chiffres
        .chars()
        .rev()
        .collect::<String>()
        .parse()
        .ok()
        .filter(|plafond| *plafond > T::from(0u8))
}

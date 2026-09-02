//! Ce qu'un refus d'Albert dit de la fenêtre réellement servie.
//!
//! Le libellé varie d'un modèle à l'autre : ces fonctions lisent les trois
//! formes relevées, et rien d'autre.

/// Amorce du refus d'Albert qui précède la vraie fenêtre du modèle.
///
/// Le libellé varie d'un modèle à l'autre, relevé le 2026-08-22 en sondant les
/// cinq modèles de conversation : "maximum context length is 16384 tokens" et
/// "context length is only 128000 tokens". Un troisième existe, sur
/// `openweight-large`, qui ne cite aucune fenêtre : "max_tokens must be at
/// least 1, got -3830". Il n'est pas rattrapable ici, la valeur ne s'y
/// déduirait que par soustraction.
const AMORCE_FENETRE_REFUSEE: &str = "context length is ";

/// Extrait la fenêtre réellement servie, citée par Albert dans un refus.
///
/// Albert déclare parfois plus large qu'il ne sert : `deepseek-v4-flash`
/// annonçait 524288 et refusait au-delà de 131072 (mesuré le 2026-08-22).
/// Amorce et suite qui encadrent le `max_tokens` de la requête refusée.
///
/// Présentes dans les deux libellés qui citent une fenêtre.
const AMORCE_SORTIE_DEMANDEE: &str = "requested ";
const SUITE_SORTIE_DEMANDEE: &str = " output tokens";

/// Amorce et suite qui encadrent la taille d'entrée réellement envoyée.
const AMORCE_ENTREE_ENVOYEE: &str = "You passed ";
const SUITE_ENTREE_ENVOYEE: &str = " input tokens";

/// Extrait la taille d'entrée que la requête refusée portait.
///
/// Ne lit que le libellé Mistral, "You passed 139117 input tokens". Ne jamais y
/// ajouter le libellé vLLM, "at least N input tokens" : ce N est une borne
/// calculée, pas une mesure et tout refus paraîtrait alors explicable.
pub fn entree_citee(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_ENTREE_ENVOYEE)?.1;
    let nombre = reste.split_once(SUITE_ENTREE_ENVOYEE)?.0;
    nombre.trim().parse().ok()
}

/// Extrait le `max_tokens` que la requête refusée demandait.
///
/// Sert à reconnaître un refus qu'un modèle honnête aurait opposé aussi.
pub fn max_tokens_cite(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_SORTIE_DEMANDEE)?.1;
    let nombre = reste.split_once(SUITE_SORTIE_DEMANDEE)?.0;
    nombre.trim().parse().ok()
}

pub fn fenetre_citee(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_FENETRE_REFUSEE)?.1;
    // "is 16384" ou "is only 128000" : un qualificatif peut s'intercaler. La
    // ponctuation arrête le saut, donc un libellé sans nombre ne rend rien.
    let chiffres: String = reste
        .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == ' ')
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    chiffres.parse().ok().filter(|&fenetre| fenetre > 0)
}

//! Ce qu'un refus d'Albert dit de la fenêtre réellement servie.
//!
//! Le libellé varie d'un modèle à l'autre. Les formes relevées et ce qu'elles
//! valent sont dans `docs/notes-techniques.md`.

/// Ce qui précède la vraie fenêtre : "context length is only 128000 tokens".
/// vLLM l'écrit dans ses deux refus de fenêtre, au 2026-10-10.
const AMORCE_FENETRE_REFUSEE: &str = "context length is ";

/// Ce qui encadre le `max_tokens` de la requête refusée. Absent de vLLM au
/// 2026-10-10.
const AMORCE_SORTIE_DEMANDEE: &str = "requested ";
const SUITE_SORTIE_DEMANDEE: &str = " output tokens";

/// Ce qui encadre la taille d'entrée réellement envoyée.
const AMORCE_ENTREE_ENVOYEE: &str = "You passed ";
const SUITE_ENTREE_ENVOYEE: &str = " input tokens";

/// Extrait la taille d'entrée que la requête refusée portait.
///
/// Ne lit que le libellé Mistral. Ne jamais y ajouter "at least N input
/// tokens" de vLLM : ce N est une borne calculée, pas une mesure.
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

/// Extrait la fenêtre que le modèle oppose, quand le refus la cite.
///
/// Albert déclare parfois plus large qu'il ne sert : le refus fait foi.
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

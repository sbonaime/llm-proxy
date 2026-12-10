//! Concordance entre ce que `/status` sert et ce que le script y lit.

use super::super::assemblage::SCRIPT;
use super::super::*;

/// Le script lit l'état par `etat.<chemin>` : un champ absent du JSON donne
/// `undefined`, qui se propage en `NaN` ou en `undefined` affiché, sans que
/// rien n'échoue. Le cas s'est produit deux fois, une mesure oubliée à la
/// sérialisation puis un champ déplacé de `proxy` vers la racine. La
/// correspondance se vérifie donc ici plutôt qu'à l'oeil sur la page.
///
/// Le chemin entier est suivi et non son premier segment : c'est le second
/// qui manquait la dernière fois.
#[test]
fn le_script_ne_lit_que_des_champs_reellement_servis() {
    let servis = serde_json::to_value(corps_de_reference()).expect("corps sérialisable");

    for chemin in chemins_lus_par_le_script() {
        let mut courant = &servis;
        for segment in chemin.split('.') {
            courant = courant.get(segment).unwrap_or_else(|| {
                panic!("le script lit `etat.{}`, que /status ne sert pas", chemin)
            });
        }
    }
}

/// Corps de `/status` de même forme que celui du handler, valeurs vides.
fn corps_de_reference() -> CorpsStatus {
    CorpsStatus {
        proxy: json!({ "version": "", "commit": "", "compile_le": "", "nom": "" }),
        backend: json!({ "url": "", "retry_actif": false, "panne": null, "pannes": [], "incidents": [] }),
        config: json!({
            "flux": false,
            "prefixe_modeles": false,
            "passthrough": false,
            "repli_defaut": "",
            "raisonnement": "",
            "timeout_secs": 0,
            "plafond_max_tokens": 0,
            "etat_persistant": false,
            "retrait_tool_calls_vides": false,
            "tool_call_id_rewrite": false,
            "tool_user_bridge": false,
            "correction_appels_texte": false,
            "spreader": false,
            "lissage": 0,
        }),
        tpm_plafond: json!(null),
        sluicer: crate::sluicer::Sluicer::pour_test().instantane(),
        throttle: Vec::new(),
        fenetres_contexte: Vec::new(),
        activite: crate::metriques::Metriques::new().instantane(),
    }
}

/// Méthodes JavaScript appelées sur une valeur lue : elles terminent un
/// chemin sans en faire partie.
const METHODES_JS: [&str; 8] = [
    "map", "reduce", "filter", "find", "forEach", "some", "join", "length",
];

/// Le chemin qui ouvre ce morceau de script, arrêté à la première méthode JS.
fn chemin_en_tete(morceau: &str) -> Option<String> {
    let brut: String = morceau
        .chars()
        .take_while(|caractere| {
            caractere.is_ascii_alphanumeric() || *caractere == '_' || *caractere == '.'
        })
        .collect();

    let segments: Vec<&str> = brut
        .split('.')
        .filter(|segment| !segment.is_empty())
        .take_while(|segment| !METHODES_JS.contains(segment))
        .collect();

    if segments.is_empty() {
        return None;
    }
    Some(segments.join("."))
}

/// Relève les chemins `etat.<a>.<b>` du script, sans dépendre d'un moteur
/// d'expressions régulières que le projet n'embarque pas.
fn chemins_lus_par_le_script() -> Vec<String> {
    let mut chemins: Vec<String> = Vec::new();

    for morceau in SCRIPT.split("etat.").skip(1) {
        let Some(chemin) = chemin_en_tete(morceau) else {
            continue;
        };
        if !chemins.contains(&chemin) {
            chemins.push(chemin);
        }
    }

    assert!(
        chemins.len() > 5,
        "relevé suspect : {} chemin(s) seulement",
        chemins.len()
    );
    chemins
}

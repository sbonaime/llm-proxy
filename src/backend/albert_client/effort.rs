//! # `reasoning_effort` refusé par un modèle
//!
//! Les valeurs admises changent d'un modèle d'Albert à l'autre :
//! `openweight-large` refuse `none`, `openweight-small` refuse `low`. Albert
//! cite la liste admise dans son refus. Le proxy la retient par modèle et
//! remplace la valeur demandée par la plus proche, sans tableau à tenir.

use crate::models::openai::ChatCompletionRequest;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Les efforts connus, du plus faible au plus fort.
///
/// L'ordre et la liste sont ceux que vLLM cite dans son refus, relevé le
/// 2026-10-09 sur `deepseek-v4-flash` : `'none', 'minimal', 'low', 'medium',
/// 'high', 'xhigh' or 'max'`. Une valeur absente d'ici est retirée de la liste
/// apprise, donc jamais proposée en remplacement.
const ECHELLE: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// Valeurs admises par modèle, apprises des refus d'Albert.
///
/// Le verrou n'est jamais tenu à travers un `await` et un verrou empoisonné
/// vaut absence d'information, comme pour la table des fenêtres.
#[derive(Clone, Default)]
pub(super) struct EffortsAdmis {
    table: Arc<Mutex<HashMap<String, Vec<String>>>>,
}

impl EffortsAdmis {
    /// Retient la liste citée par un refus. Vrai si le refus portait sur
    /// `reasoning_effort`.
    pub(super) fn apprendre(&self, modele: &str, refus: &str) -> bool {
        let Some(admises) = valeurs_admises(refus) else {
            return false;
        };
        if let Ok(mut table) = self.table.lock() {
            table.insert(modele.to_string(), admises);
        }
        true
    }

    /// Oublie ce qui a été appris sous ces noms.
    ///
    /// Appelé quand un alias change de modèle amont : les valeurs admises
    /// dépendent du moteur, et rien ne dit que le nouveau soit du même.
    pub(super) fn oublier(&self, modeles: &[String]) {
        if modeles.is_empty() {
            return;
        }
        if let Ok(mut table) = self.table.lock() {
            for modele in modeles {
                table.remove(modele);
            }
        }
    }

    /// Remplace un effort que le modèle refuse par la valeur admise la plus
    /// proche. Vrai si la requête a changé.
    pub(super) fn ajuster(&self, requete: &mut ChatCompletionRequest) -> bool {
        let admises = match self.table.lock() {
            Ok(table) => table.get(&requete.model).cloned(),
            Err(_) => None,
        };
        let Some(admises) = admises else {
            return false;
        };
        let Some(demandee) = requete
            .extra
            .get("reasoning_effort")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            return false;
        };
        if admises.contains(&demandee) {
            return false;
        }
        let Some(choisie) = plus_proche(&demandee, &admises) else {
            return false;
        };

        tracing::info!(
            "🧠 {} n'admet pas reasoning_effort={}, remplacé par {}",
            requete.model,
            demandee,
            choisie
        );
        requete
            .extra
            .insert("reasoning_effort".to_string(), Value::String(choisie));
        true
    }
}

/// Liste des efforts admis citée par un refus d'Albert.
///
/// Deux formes relevées : vLLM ("Input should be 'low', 'medium' or 'high'")
/// et Mistral ("Supported values are: ['none', 'high']").
fn valeurs_admises(refus: &str) -> Option<Vec<String>> {
    if !refus.contains("reasoning_effort") {
        return None;
    }
    let debut = ["Input should be", "Supported values are"]
        .iter()
        .find_map(|marque| refus.find(marque).map(|i| i + marque.len()))?;
    let suite = &refus[debut..];
    // La liste s'arrête au guillemet (échappé ou non) ou au crochet fermant.
    let fin = suite.find(['"', '\\', ']']).unwrap_or(suite.len());

    let admises: Vec<String> = suite[..fin]
        .split('\'')
        .filter(|morceau| ECHELLE.contains(morceau))
        .map(str::to_string)
        .collect();
    (!admises.is_empty()).then_some(admises)
}

/// Valeur admise la plus proche sur l'échelle, la plus faible en cas
/// d'égalité.
fn plus_proche(demandee: &str, admises: &[String]) -> Option<String> {
    let rang = |valeur: &str| ECHELLE.iter().position(|connue| *connue == valeur);
    let cible = rang(demandee)?;
    admises
        .iter()
        .filter_map(|valeur| Some((rang(valeur)?, valeur)))
        .min_by_key(|(r, _)| (r.abs_diff(cible), *r))
        .map(|(_, valeur)| valeur.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const REFUS_VLLM: &str = r#"Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"1 validation error:\n {'type': 'literal_error', 'loc': ('body', 'reasoning_effort'), 'msg': \"Input should be 'low', 'medium' or 'high'\", 'input': 'none'"#;
    const REFUS_MISTRAL: &str = r#"Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"reasoning_effort=low is not supported by Mistral models. Supported values are: ['none', 'high'].","type":"BadRequestError"}}}"#;

    fn requete(modele: &str, effort: &str) -> ChatCompletionRequest {
        serde_json::from_value(json!({
            "model": modele,
            "messages": [{"role": "user", "content": "x"}],
            "reasoning_effort": effort,
        }))
        .expect("requête de test valide")
    }

    #[test]
    fn lit_la_liste_des_deux_formes_de_refus() {
        assert_eq!(
            valeurs_admises(REFUS_VLLM),
            Some(vec!["low".into(), "medium".into(), "high".into()])
        );
        assert_eq!(
            valeurs_admises(REFUS_MISTRAL),
            Some(vec!["none".into(), "high".into()])
        );
    }

    /// Le refus que vLLM renvoie vraiment, relevé sur `deepseek-v4-flash` le
    /// 2026-10-09. Sans `max` dans l'échelle, la liste apprise s'arrêtait à
    /// `xhigh` et le dernier cran du modèle restait hors d'atteinte.
    #[test]
    fn lit_les_sept_crans_que_vllm_cite() {
        let refus = r#"Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"1 validation error:\n {'type': 'literal_error', 'loc': ('body', 'reasoning_effort'), 'msg': \"Input should be 'none', 'minimal', 'low', 'medium', 'high', 'xhigh' or 'max'\", 'input': 'zzz'"#;
        assert_eq!(
            valeurs_admises(refus),
            Some(vec![
                "none".into(),
                "minimal".into(),
                "low".into(),
                "medium".into(),
                "high".into(),
                "xhigh".into(),
                "max".into()
            ])
        );
    }

    #[test]
    fn ignore_un_refus_sans_rapport() {
        let refus = "Erreur HTTP 400 depuis Albert API: This model's maximum \
                     context length is 131072 tokens. Input should be shorter.";
        assert_eq!(valeurs_admises(refus), None);
    }

    #[test]
    fn choisit_la_valeur_la_plus_proche() {
        let vllm = ["low".to_string(), "medium".into(), "high".into()];
        let mistral = ["none".to_string(), "high".into()];
        assert_eq!(plus_proche("none", &vllm).as_deref(), Some("low"));
        assert_eq!(plus_proche("xhigh", &vllm).as_deref(), Some("high"));
        // À égale distance de none et de high, la plus faible l'emporte.
        assert_eq!(plus_proche("low", &mistral).as_deref(), Some("none"));
        assert_eq!(plus_proche("inconnue", &vllm), None);
    }

    #[test]
    fn remplace_seulement_apres_un_refus_du_meme_modele() {
        let efforts = EffortsAdmis::default();
        let mut large = requete("openweight-large", "none");
        assert!(!efforts.ajuster(&mut large));

        assert!(efforts.apprendre("openweight-large", REFUS_VLLM));
        assert!(efforts.ajuster(&mut large));
        assert_eq!(large.extra["reasoning_effort"], "low");

        // Valeur déjà admise ou autre modèle : rien ne change.
        assert!(!efforts.ajuster(&mut large));
        let mut small = requete("openweight-small", "none");
        assert!(!efforts.ajuster(&mut small));
    }
}

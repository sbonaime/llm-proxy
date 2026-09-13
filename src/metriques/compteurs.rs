//! # Compteurs nommés
//!
//! Une table `nom -> nombre d'occurrences`, avec l'instant de la dernière.
//! Quatre familles s'en servent : les corrections appliquées, les refus 429 par
//! type de limite, les erreurs renvoyées au client par statut et les requêtes
//! par endpoint.
//!
//! Les noms sont des chaînes statiques ou des libellés issus d'énumérations du
//! proxy : leur nombre est donc borné et la table ne peut pas enfler au fil du
//! trafic. C'est la raison pour laquelle rien n'est indexé par nom d'outil, par
//! exemple, qui viendrait du client et n'aurait aucune borne.

use std::collections::HashMap;
use std::time::SystemTime;

/// Une famille de compteurs.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Compteurs {
    table: HashMap<String, Compteur>,
}

/// Heure système et non `Instant` : la date survit au redémarrage.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Compteur {
    total: u64,
    derniere: SystemTime,
}

/// Une ligne de compteur, telle que la page d'état la montre.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstantaneCompteur {
    pub nom: String,
    pub total: u64,
    /// Ancienneté de la dernière occurrence, en secondes.
    pub derniere_il_y_a_secs: u64,
}

impl Compteurs {
    /// Note une occurrence de `nom`.
    pub fn incrementer(&mut self, nom: &str) {
        let maintenant = SystemTime::now();
        self.table
            .entry(nom.to_string())
            .and_modify(|compteur| {
                compteur.total += 1;
                compteur.derniere = maintenant;
            })
            .or_insert(Compteur {
                total: 1,
                derniere: maintenant,
            });
    }

    /// Total toutes lignes confondues.
    pub fn total(&self) -> u64 {
        self.table.values().map(|compteur| compteur.total).sum()
    }

    /// Instantané trié du plus fréquent au moins fréquent.
    pub fn instantane(&self) -> Vec<InstantaneCompteur> {
        let maintenant = SystemTime::now();
        let mut lignes: Vec<InstantaneCompteur> = self
            .table
            .iter()
            .map(|(nom, compteur)| InstantaneCompteur {
                nom: nom.clone(),
                total: compteur.total,
                // Horloge reculée : zéro plutôt qu'une erreur.
                derniere_il_y_a_secs: maintenant
                    .duration_since(compteur.derniere)
                    .map_or(0, |ecart| ecart.as_secs()),
            })
            .collect();

        lignes.sort_by_key(|ligne| std::cmp::Reverse(ligne.total));
        lignes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_occurrences_s_additionnent_par_nom() {
        let mut compteurs = Compteurs::default();
        compteurs.incrementer("tool_calls_xml");
        compteurs.incrementer("tool_calls_xml");
        compteurs.incrementer("arguments_json_repares");

        let instantane = compteurs.instantane();
        assert_eq!(instantane.len(), 2);
        // Trié du plus fréquent au moins fréquent.
        assert_eq!(instantane[0].nom, "tool_calls_xml");
        assert_eq!(instantane[0].total, 2);
        assert_eq!(instantane[1].total, 1);
        assert_eq!(compteurs.total(), 3);
    }

    #[test]
    fn une_famille_vide_n_a_ni_ligne_ni_total() {
        let compteurs = Compteurs::default();
        assert!(compteurs.instantane().is_empty());
        assert_eq!(compteurs.total(), 0);
    }
}

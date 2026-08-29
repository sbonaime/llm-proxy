//! # La vue servie à la page d'état
//!
//! [`Instantane`] est ce que `GET /status` sérialise, et la méthode qui le
//! construit purge au passage les fenêtres glissantes. Séparé des compteurs
//! eux-mêmes : ceux-ci s'incrémentent à chaque requête, la vue ne se construit
//! que toutes les cinq secondes, quand une page d'état est ouverte.

use super::compteurs::InstantaneCompteur;
use super::modeles::{InstantaneClient, InstantaneModele};
use super::Metriques;
use std::time::Instant;

/// Vue complète de l'activité, telle que la page d'état la sérialise.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Instantane {
    pub fonctionne_depuis_secs: u64,
    pub modeles: Vec<InstantaneModele>,
    /// Mêmes appels, vus par client : qui consomme le quota par minute.
    pub clients: Vec<InstantaneClient>,
    pub corrections: Vec<InstantaneCompteur>,
    /// Corrections appliquées, toutes étiquettes confondues. Des interventions,
    /// pas des requêtes réparées : une requête en demande parfois plusieurs, à
    /// l'aller comme au retour. Le taux rapporté aux requêtes traitées peut donc
    /// dépasser 100 %.
    pub corrections_total: u64,
    /// Requêtes passées par les corrections, dénominateur de leur taux.
    pub requetes_traitees: u64,
    pub refus_429: Vec<InstantaneCompteur>,
    pub erreurs_client: Vec<InstantaneCompteur>,
    pub reprises_coupees: u64,
    /// Requêtes retenues devant une fenêtre TPM pleine, et temps cumulé.
    /// Zéro veut dire "jamais retenu", pas "portillon inactif".
    pub attentes_tpm: u64,
    pub attente_tpm_totale_ms: u64,
    pub endpoints: Vec<InstantaneCompteur>,

    /// Pertes de traduction, par type. Ne concerne que `/v1/messages` : sur
    /// `/v1/chat/completions` aucune traduction n'a lieu.
    pub pertes_traduction: Vec<InstantaneCompteur>,
    /// Part des passes de traduction n'ayant rien laissé de côté, en pourcent.
    /// `None` tant qu'aucune traduction n'a eu lieu.
    pub fidelite_pct: Option<u32>,
    pub passes_traduction: u64,
    pub stop_reasons: Vec<InstantaneCompteur>,
    /// Messages transmis à Albert pour cent messages reçus du client. Au-delà
    /// de 100, la traduction ajoute des tours (pontage `tool` vers `user`,
    /// éclatement des `tool_result`). `None` sans traduction.
    pub expansion_messages_pct: Option<u32>,

    /// Énergie et gaz à effet de serre cumulés sur les appels dont Albert a
    /// rendu l'empreinte, et le nombre de ces appels : le cumul ne se lit que
    /// rapporté à eux.
    pub empreinte_kwh: f64,
    pub empreinte_kgco2: f64,
    pub appels_avec_empreinte: u64,
}

impl Metriques {
    /// Vue complète de l'activité.
    pub fn instantane(&self) -> Instantane {
        let Ok(mut etat) = self.etat.lock() else {
            return Instantane {
                fonctionne_depuis_secs: self.duree_fonctionnement().as_secs(),
                modeles: Vec::new(),
                clients: Vec::new(),
                corrections: Vec::new(),
                corrections_total: 0,
                requetes_traitees: 0,
                refus_429: Vec::new(),
                erreurs_client: Vec::new(),
                reprises_coupees: 0,
                attentes_tpm: 0,
                attente_tpm_totale_ms: 0,
                endpoints: Vec::new(),
                pertes_traduction: Vec::new(),
                fidelite_pct: None,
                passes_traduction: 0,
                stop_reasons: Vec::new(),
                expansion_messages_pct: None,
                empreinte_kwh: 0.0,
                empreinte_kgco2: 0.0,
                appels_avec_empreinte: 0,
            };
        };

        let maintenant = Instant::now();
        let mut modeles: Vec<InstantaneModele> = etat
            .modeles
            .iter_mut()
            .map(|(nom, stats)| stats.instantane(nom, maintenant))
            .collect();
        modeles.sort_by_key(|ligne| std::cmp::Reverse(ligne.requetes));

        let mut clients: Vec<InstantaneClient> = etat
            .clients
            .iter_mut()
            .map(|(nom, stats)| stats.instantane_client(nom, maintenant))
            .collect();
        clients.sort_by_key(|ligne| std::cmp::Reverse(ligne.jetons_entree_minute));

        Instantane {
            fonctionne_depuis_secs: self.duree_fonctionnement().as_secs(),
            modeles,
            clients,
            corrections: etat.corrections.instantane(),
            corrections_total: etat.corrections.total(),
            requetes_traitees: etat.requetes_traitees,
            refus_429: etat.refus_429.instantane(),
            erreurs_client: etat.erreurs_client.instantane(),
            reprises_coupees: etat.reprises_coupees,
            attentes_tpm: etat.attentes_tpm,
            attente_tpm_totale_ms: etat.attente_tpm_totale_ms,
            endpoints: etat.endpoints.instantane(),
            pertes_traduction: etat.pertes_traduction.instantane(),
            fidelite_pct: part(etat.passes_sans_perte, etat.passes_traduction),
            passes_traduction: etat.passes_traduction,
            stop_reasons: etat.stop_reasons.instantane(),
            expansion_messages_pct: part(etat.messages_sortants, etat.messages_entrants),
            empreinte_kwh: etat.empreinte_kwh,
            empreinte_kgco2: etat.empreinte_kgco2,
            appels_avec_empreinte: etat.appels_avec_empreinte,
        }
    }
}

/// Part de `numerateur` dans `total`, en pourcent, ou `None` si le total est nul.
///
/// Un pourcentage calculé sur zéro observation ne vaut rien : mieux vaut ne
/// rien afficher qu'un "0 %" ou un "100 %" qui n'a jamais été mesuré.
fn part(numerateur: u64, total: u64) -> Option<u32> {
    if total == 0 {
        return None;
    }
    Some((numerateur * 100 / total) as u32)
}

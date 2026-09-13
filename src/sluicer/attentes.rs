//! # Ce que le sluicer retient à l'instant et ce qu'il a retenu
//!
//! Une requête retenue ne laisse aucune trace ailleurs : elle n'est ni un refus
//! ni une erreur et la page d'état ne montrerait rien pendant qu'elle attend.
//! Ce registre existe pour ça et le garde qui l'alimente tombe sur tous les
//! chemins de sortie, y compris l'abandon du client.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Compteur des identifiants d'attente, unique au processus.
static PROCHAINE_ATTENTE: AtomicU64 = AtomicU64::new(0);

/// Là où une requête attend. Les quatre chemins calculent la même fenêtre, mais
/// ne se lisent pas pareil sur la page d'état.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Nature {
    /// Avant l'envoi : la requête n'est pas encore partie.
    Portillon,
    /// Après un 429 : la requête repart quand la fenêtre rouvre.
    Reprise,
    /// Après un 502 ou un 503 : Albert est tombé, la requête repart tant qu'il
    /// n'est pas revenu. Séparée de [`Nature::Reprise`] parce qu'elle ne
    /// s'arrête pas d'elle-même.
    Panne,
    /// Après la réponse : la fin est retenue pour le tour suivant.
    Spreader,
}

impl Nature {
    pub(super) fn nom(self) -> &'static str {
        match self {
            Nature::Portillon => "portillon",
            Nature::Reprise => "reprise",
            Nature::Panne => "panne",
            Nature::Spreader => "spreader",
        }
    }
}

/// Une attente en cours.
pub(super) struct Attente {
    pub(super) modele: String,
    pub(super) nature: Nature,
    /// Ce qui retient, quand la nature ne suffit pas : la fenêtre qui commande
    /// pour le portillon, le lissage ou la fenêtre pour le spreader. Vide
    /// ailleurs, une reprise et une panne se lisant à leur seul nom.
    pub(super) cause: &'static str,
    pub(super) debut: Instant,
    pub(super) fin_prevue: Instant,
}

#[derive(Default)]
struct Etat {
    /// Les attentes en cours, par identifiant.
    en_cours: HashMap<u64, Attente>,
    /// Attentes achevées, par nature, avec leur temps cumulé.
    portillon: u64,
    /// Le détail du portillon, par plafond qui a bloqué.
    portillon_rpm: u64,
    portillon_tpm: u64,
    reprise: u64,
    panne: u64,
    spreader: u64,
    total_ms: u64,
    /// Le même cumul, séparé : l'attente avant l'envoi d'un côté, celle de la
    /// reprise après un 429 de l'autre. Les comparer dit ce que la régulation
    /// coûte et ce qu'elle remplace.
    ms_retenue: u64,
    ms_reprise: u64,
    /// Requêtes qui ont attendu au portillon et ont pris un 429 quand même :
    /// la preuve qu'un plafond appliqué est faux.
    refus_apres_retenue: u64,
    /// Temps réel pendant lequel au moins une requête attendait.
    ///
    /// Différent de `total_ms`, qui additionne les attentes simultanées : vingt
    /// requêtes retenues une minute ensemble font vingt minutes cumulées pour
    /// une minute d'horloge. C'est celui-ci qui se compare à la durée de vie du
    /// proxy.
    occupe_ms: u64,
    /// Début de la période d'occupation en cours, tant qu'une attente dure.
    occupe_depuis: Option<Instant>,
}

/// Le registre des attentes, partagé avec le reste du sluicer.
#[derive(Clone, Default)]
pub(super) struct Attentes {
    etat: Arc<Mutex<Etat>>,
}

impl Attentes {
    /// Inscrit une attente et rend le garde qui la retirera.
    pub(super) fn ouvrir(
        &self,
        modele: &str,
        nature: Nature,
        cause: &'static str,
        prevue: Duration,
    ) -> GardeAttente {
        let id = PROCHAINE_ATTENTE.fetch_add(1, Ordering::Relaxed);
        let maintenant = Instant::now();
        if let Ok(mut etat) = self.etat.lock() {
            // Première attente du lot : la période d'occupation commence.
            if etat.en_cours.is_empty() {
                etat.occupe_depuis = Some(maintenant);
            }
            etat.en_cours.insert(
                id,
                Attente {
                    modele: modele.to_string(),
                    nature,
                    cause,
                    debut: maintenant,
                    fin_prevue: maintenant + prevue,
                },
            );
        }
        GardeAttente {
            attentes: self.clone(),
            id,
        }
    }

    /// Note qu'un 429 est tombé sur une requête que le portillon avait retenue.
    pub(super) fn noter_refus_apres_retenue(&self) {
        if let Ok(mut etat) = self.etat.lock() {
            etat.refus_apres_retenue += 1;
        }
    }

    /// Repousse ou avance la fin prévue d'une attente en cours.
    ///
    /// Le spreader recalcule sa retenue à chaque tick : sans cette mise à
    /// jour, le décompte de la page resterait celui de la première estimation.
    fn ajuster(&self, id: u64, reste: Duration) {
        if let Ok(mut etat) = self.etat.lock() {
            if let Some(attente) = etat.en_cours.get_mut(&id) {
                attente.fin_prevue = Instant::now() + reste;
            }
        }
    }

    /// Retire une attente et la compte, avec sa durée réelle.
    fn fermer(&self, id: u64) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        let Some(attente) = etat.en_cours.remove(&id) else {
            return;
        };
        let duree = attente.debut.elapsed().as_millis() as u64;
        etat.total_ms += duree;
        match attente.nature {
            Nature::Portillon | Nature::Spreader => etat.ms_retenue += duree,
            Nature::Reprise => etat.ms_reprise += duree,
            Nature::Panne => {}
        }

        // Dernière attente du lot : la période d'occupation se referme.
        if etat.en_cours.is_empty() {
            if let Some(depuis) = etat.occupe_depuis.take() {
                etat.occupe_ms += depuis.elapsed().as_millis() as u64;
            }
        }

        match attente.nature {
            Nature::Portillon => {
                etat.portillon += 1;
                // Par plafond aussi : savoir lequel des deux freine vaut mieux
                // qu'un total, les remèdes n'étant pas les mêmes.
                if attente.cause == "RPM" {
                    etat.portillon_rpm += 1;
                } else if attente.cause == "TPM" {
                    etat.portillon_tpm += 1;
                }
            }
            Nature::Reprise => etat.reprise += 1,
            Nature::Panne => etat.panne += 1,
            Nature::Spreader => etat.spreader += 1,
        }
    }

    /// Reprend les compteurs lus dans `etat.json`.
    pub(super) fn reprendre(&self, lu: Compteurs) {
        if let Ok(mut etat) = self.etat.lock() {
            etat.portillon = lu.portillon;
            etat.portillon_rpm = lu.portillon_rpm;
            etat.portillon_tpm = lu.portillon_tpm;
            etat.reprise = lu.reprise;
            etat.panne = lu.panne;
            etat.spreader = lu.spreader;
            etat.total_ms = lu.total_ms;
            etat.ms_retenue = lu.ms_retenue;
            etat.ms_reprise = lu.ms_reprise;
            etat.refus_apres_retenue = lu.refus_apres_retenue;
            etat.occupe_ms = lu.occupe_ms;
        }
    }

    /// Les attentes en cours, la plus ancienne d'abord, avec les compteurs.
    pub(super) fn instantane(&self) -> (Vec<EnCours>, Compteurs) {
        let Ok(etat) = self.etat.lock() else {
            return (Vec::new(), Compteurs::default());
        };
        let maintenant = Instant::now();
        let mut en_cours: Vec<EnCours> = etat
            .en_cours
            .values()
            .map(|a| EnCours {
                modele: a.modele.clone(),
                nature: a.nature,
                cause: a.cause,
                depuis: maintenant.saturating_duration_since(a.debut),
                reste: a.fin_prevue.saturating_duration_since(maintenant),
            })
            .collect();
        en_cours.sort_by_key(|a| std::cmp::Reverse(a.depuis));
        (
            en_cours,
            Compteurs {
                ms_retenue: etat.ms_retenue,
                ms_reprise: etat.ms_reprise,
                refus_apres_retenue: etat.refus_apres_retenue,
                portillon: etat.portillon,
                portillon_rpm: etat.portillon_rpm,
                portillon_tpm: etat.portillon_tpm,
                reprise: etat.reprise,
                panne: etat.panne,
                spreader: etat.spreader,
                total_ms: etat.total_ms,
                // La période en cours compte déjà : sans elle, une longue
                // retenue ne paraîtrait qu'une fois terminée.
                occupe_ms: etat.occupe_ms
                    + etat
                        .occupe_depuis
                        .map(|depuis| depuis.elapsed().as_millis() as u64)
                        .unwrap_or(0),
            },
        )
    }
}

/// Une attente telle que la page la lira.
pub(super) struct EnCours {
    pub(super) modele: String,
    pub(super) nature: Nature,
    pub(super) cause: &'static str,
    pub(super) depuis: Duration,
    pub(super) reste: Duration,
}

/// Ce qui a été retenu depuis le démarrage, par nature.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Compteurs {
    pub(super) portillon: u64,
    pub(super) portillon_rpm: u64,
    pub(super) portillon_tpm: u64,
    pub(super) reprise: u64,
    pub(super) panne: u64,
    pub(super) spreader: u64,
    pub(super) total_ms: u64,
    /// Le cumul séparé : attente avant l'envoi d'un côté, attente de reprise
    /// après un 429 de l'autre.
    pub(super) ms_retenue: u64,
    pub(super) ms_reprise: u64,
    /// Requêtes retenues qui ont pris un 429 malgré tout.
    pub(super) refus_apres_retenue: u64,
    /// Temps réel où au moins une requête attendait, périodes simultanées
    /// comptées une seule fois.
    pub(super) occupe_ms: u64,
}

/// Tient une attente inscrite au registre le temps qu'elle dure.
///
/// Publique parce que la couche de reprise en tient une pendant son sommeil,
/// sans rien savoir d'autre du sluicer.
pub struct GardeAttente {
    attentes: Attentes,
    id: u64,
}

impl GardeAttente {
    /// Met à jour le temps qu'il reste à attendre, quand l'appelant le
    /// recalcule.
    pub fn ajuster(&self, reste: Duration) {
        self.attentes.ajuster(self.id, reste);
    }
}

impl Drop for GardeAttente {
    fn drop(&mut self) {
        self.attentes.fermer(self.id);
    }
}

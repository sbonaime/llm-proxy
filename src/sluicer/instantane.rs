//! # Ce que le sluicer donne à voir
//!
//! La page d'état ne calcule rien : elle affiche ces valeurs telles quelles.
//! Le portillon, la reprise et la retenue ne laissent aucune autre trace,
//! n'étant ni des refus ni des erreurs.

use super::plafonds::Pose;
use super::Sluicer;

/// L'état du sluicer à un instant, sérialisé dans `/status`.
#[derive(serde::Serialize)]
pub struct InstantaneSluicer {
    pub plafonds: VuePlafonds,
    /// Une entrée par modèle dont la fenêtre porte encore quelque chose.
    pub fenetres: Vec<VueFenetre>,
    /// Ce qui est retenu à cet instant précis.
    pub en_cours: Vec<VueAttente>,
    pub compteurs: VueCompteurs,
    pub prediction: VuePrediction,
    /// Consommation depuis minuit UTC, par modèle.
    pub journee: Vec<VueJournee>,
    /// Ancienneté du dernier relevé réussi, `None` s'il n'y en a pas eu.
    pub journee_relevee_il_y_a_secs: Option<u64>,
}

#[derive(serde::Serialize)]
pub struct VuePlafonds {
    /// Un seul plafond de jetons pour tous les modèles : le compte n'en nomme
    /// aucun.
    pub tpm: Option<VuePlafond>,
    /// Les plafonds de jetons par modèle, quand la déduction les a rattachés.
    pub tpm_modeles: Vec<VuePlafondModele>,
    pub rpm: Vec<VuePlafondModele>,
    /// Vrai quand la déduction a réussi : `tpm` ne sert plus alors que de
    /// repli et la page n'a pas à l'afficher.
    pub compte_aligne: bool,
    /// Quotas journaliers, connus seulement des modèles qui en ont déjà refusé
    /// un. Vides tant qu'aucun refus n'en a cité.
    pub rpd: Vec<VuePlafondModele>,
    pub tpd: Vec<VuePlafondModele>,
    /// Le refus d'authentification en cours, quand la clé est périmée ou
    /// invalide. Sans lui, la page montre un compte vide sans dire pourquoi.
    pub cle_refusee: Option<VueRefusCle>,
}

/// Une clé refusée par Albert, avec le code et l'ancienneté du refus.
#[derive(serde::Serialize)]
pub struct VueRefusCle {
    pub code: u16,
    pub depuis_secs: u64,
}

/// Ce qu'un modèle a consommé depuis minuit UTC, en face de son quota du jour
/// quand un refus l'a déjà cité.
#[derive(serde::Serialize)]
pub struct VueJournee {
    pub modele: String,
    pub requetes: u64,
    pub jetons: u64,
    pub rpd: Option<u64>,
    pub tpd: Option<u64>,
}

#[derive(serde::Serialize)]
pub struct VuePlafond {
    pub valeur: u64,
    /// D'où vient le chiffre : relevé, cité par un refus ou constaté.
    pub source: String,
    pub depuis_secs: u64,
}

#[derive(serde::Serialize)]
pub struct VuePlafondModele {
    pub modele: String,
    pub valeur: u64,
    pub source: String,
    pub depuis_secs: u64,
}

#[derive(serde::Serialize)]
pub struct VueFenetre {
    pub modele: String,
    pub jetons_minute: u64,
    pub requetes_minute: u64,
    /// Part du plafond occupée. Nulle sans plafond connu : aucun contrôle ne
    /// s'applique alors et un pourcentage sans dénominateur tromperait.
    pub occupation_pct: Option<u32>,
    /// Secondes avant que la plus ancienne entrée sorte de la minute, et les
    /// jetons qu'elle rendra. La page en fait un "ça repart dans N s".
    pub liberation_secs: Option<u64>,
    pub jetons_liberes: Option<u64>,
}

#[derive(serde::Serialize)]
pub struct VueAttente {
    pub modele: String,
    /// `portillon`, `reprise`, `panne` ou `spreader`.
    pub nature: String,
    /// Ce qui retient quand la nature ne suffit pas : `RPM` ou `TPM` pour le
    /// portillon, vide ailleurs.
    pub cause: String,
    pub depuis_secs: u64,
    pub reste_secs: u64,
}

#[derive(serde::Serialize)]
pub struct VueCompteurs {
    pub portillon: u64,
    /// Le détail du portillon : lequel des deux plafonds a fait attendre.
    pub portillon_rpm: u64,
    pub portillon_tpm: u64,
    pub reprise: u64,
    pub panne: u64,
    pub spreader: u64,
    pub total_ms: u64,
    /// Le cumul séparé : ce que la régulation fait attendre avant l'envoi, ce
    /// que la reprise fait attendre après un 429. La carte gain compare les
    /// deux moyennes.
    pub ms_retenue: u64,
    pub ms_reprise: u64,
    /// Requêtes retenues qui ont pris un 429 malgré tout : la seule mesure qui
    /// puisse démentir la régulation.
    pub refus_apres_retenue: u64,
    /// Le premier palier de reprise, quand aucune n'a encore eu lieu et qu'il
    /// faut bien une référence pour comparer.
    pub reprise_palier_secs: u64,
    /// Temps réel où au moins une requête attendait. À comparer à la durée de
    /// vie du proxy ; `total_ms`, qui additionne les attentes simultanées, ne
    /// s'y compare pas.
    pub occupe_ms: u64,
}

#[derive(serde::Serialize)]
pub struct VuePrediction {
    /// Écart de la dernière prédiction au compte d'Albert, en pourcent.
    pub derniere_ecart_pct: Option<f32>,
    pub tours_connus: usize,
}

impl Sluicer {
    /// L'état du portillon, pour la page d'état.
    pub fn instantane(&self) -> InstantaneSluicer {
        let tpm = self.plafonds.tpm_pose();
        let (attentes, compteurs) = self.registre.instantane();
        let (derniere_ecart_pct, tours_connus) = self.prediction.instantane();
        let rpd = self.plafonds.rpd_poses();
        let tpd = self.plafonds.tpd_poses();

        InstantaneSluicer {
            plafonds: self.vue_plafonds(tpm, &rpd, &tpd),
            fenetres: self.vue_fenetres(),
            en_cours: attentes
                .into_iter()
                .map(|a| VueAttente {
                    modele: a.modele,
                    nature: a.nature.nom().to_string(),
                    cause: a.cause.to_string(),
                    depuis_secs: a.depuis.as_secs(),
                    reste_secs: a.reste.as_secs(),
                })
                .collect(),
            compteurs: VueCompteurs {
                portillon: compteurs.portillon,
                portillon_rpm: compteurs.portillon_rpm,
                portillon_tpm: compteurs.portillon_tpm,
                reprise: compteurs.reprise,
                panne: compteurs.panne,
                spreader: compteurs.spreader,
                total_ms: compteurs.total_ms,
                ms_retenue: compteurs.ms_retenue,
                ms_reprise: compteurs.ms_reprise,
                refus_apres_retenue: compteurs.refus_apres_retenue,
                reprise_palier_secs: crate::backend::retry::BACKOFF_SECONDS[0],
                occupe_ms: compteurs.occupe_ms,
            },
            prediction: VuePrediction {
                derniere_ecart_pct,
                tours_connus,
            },
            journee: self.vue_journee(&rpd, &tpd),
            journee_relevee_il_y_a_secs: self
                .journee
                .releve_il_y_a()
                .map(|depuis| depuis.as_secs()),
        }
    }

    /// Les plafonds en vigueur, global et par modèle.
    fn vue_plafonds(&self, tpm: Option<Pose>, rpd: &[VuePose], tpd: &[VuePose]) -> VuePlafonds {
        VuePlafonds {
            tpm: tpm.map(|pose| VuePlafond {
                valeur: pose.valeur,
                source: pose.source.to_string(),
                depuis_secs: pose.depuis.elapsed().as_secs(),
            }),
            tpm_modeles: vues_par_modele(&self.plafonds.tpm_poses()),
            rpm: vues_par_modele(&self.plafonds.rpm_poses()),
            compte_aligne: self.plafonds.aligne(),
            rpd: vues_par_modele(rpd),
            tpd: vues_par_modele(tpd),
            cle_refusee: self.plafonds.refus_cle().map(|refus| VueRefusCle {
                code: refus.code,
                depuis_secs: refus.depuis.elapsed().as_secs(),
            }),
        }
    }

    /// Ce que porte la minute écoulée, modèle par modèle.
    ///
    /// L'occupation se calcule sur le plafond du modèle, pas sur le global :
    /// depuis la déduction par rang, deux modèles n'ont pas le même.
    fn vue_fenetres(&self) -> Vec<VueFenetre> {
        self.fenetres
            .instantane()
            .into_iter()
            .map(|charge| {
                let plafond = self
                    .plafonds
                    .tpm_de(&charge.modele)
                    .filter(|valeur| *valeur > 0);
                VueFenetre {
                    occupation_pct: plafond.map(|valeur| (charge.jetons * 100 / valeur) as u32),
                    modele: charge.modele,
                    jetons_minute: charge.jetons,
                    requetes_minute: charge.requetes,
                    liberation_secs: charge.liberation_secs,
                    jetons_liberes: charge.jetons_liberes,
                }
            })
            .collect()
    }

    /// La consommation du jour, avec le quota journalier de chaque modèle.
    fn vue_journee(&self, rpd: &[VuePose], tpd: &[VuePose]) -> Vec<VueJournee> {
        self.journee
            .consommations()
            .into_iter()
            .map(|(modele, conso)| VueJournee {
                requetes: conso.total_requetes(),
                jetons: conso.total_jetons(),
                rpd: quota(rpd, &modele),
                tpd: quota(tpd, &modele),
                modele,
            })
            .collect()
    }
}

/// Un plafond posé sur un modèle, tel que `plafonds` les rend.
type VuePose = (String, super::plafonds::Pose);

/// Le quota d'un modèle dans une table de plafonds, s'il y figure.
fn quota(poses: &[VuePose], modele: &str) -> Option<u64> {
    poses
        .iter()
        .find(|(nom, _)| nom == modele)
        .map(|(_, pose)| pose.valeur)
}

/// Les plafonds d'une table, mis en forme pour la page.
fn vues_par_modele(poses: &[(String, super::plafonds::Pose)]) -> Vec<VuePlafondModele> {
    poses
        .iter()
        .map(|(modele, pose)| VuePlafondModele {
            modele: modele.clone(),
            valeur: pose.valeur,
            source: pose.source.to_string(),
            depuis_secs: pose.depuis.elapsed().as_secs(),
        })
        .collect()
}

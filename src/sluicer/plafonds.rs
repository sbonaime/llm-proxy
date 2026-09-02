//! # Les deux plafonds d'Albert et d'où ils viennent
//!
//! Les jetons par minute se relèvent sur le compte : `/v1/me/info` en donne la
//! valeur et une seule suffit tant qu'elle vaut pour tous les modèles.
//!
//! Les requêtes par minute, non : le compte les déclare par `router_id` sans
//! dire quel routeur sert quel modèle, et leurs valeurs diffèrent d'un facteur
//! cinquante. Le rang comble ce trou, voir [`aligner`] : chez Albert un modèle
//! est un routeur, et les identifiants suivent l'ordre de création. La
//! déduction ne vaut que si les deux listes ont la même longueur.
//!
//! Le refus reste au-dessus de tout : il répond à un modèle précis et cite son
//! plafond. Même raisonnement que la fenêtre de contexte apprise dans
//! [`crate::backend::albert_client`] : la déclaration ne suffit pas,
//! l'observation tranche.

use anyhow::{Context, Result};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attente maximale avant l'envoi quand la fenêtre de jetons est pleine.
///
/// Un peu plus que la fenêtre glissante de 60 s. À 20 s, la requête partait
/// vers un 429 certain et brûlait les quatre tentatives de reprise.
pub(super) const ATTENTE_TPM_MAX: Duration = Duration::from_secs(65);

/// Même valeur et même raison pour les requêtes : au-delà de la fenêtre, la
/// saturation vient d'ailleurs.
pub(super) const ATTENTE_RPM_MAX: Duration = Duration::from_secs(65);

/// Intervalle du relevé des plafonds sur le compte.
///
/// Albert change ses quotas sans préavis. Six heures suffisent : le proxy sert
/// une machine, pas une flotte et un plafond faux ne coûte au pire qu'une
/// attente de [`ATTENTE_TPM_MAX`] par requête.
pub(super) const RELEVE_PLAFONDS: Duration = Duration::from_secs(6 * 3600);

/// Délai de l'appel à `/v1/me/info`, court : la réponse tient en un objet et
/// le relevé ne doit pas retarder le démarrage.
const TIMEOUT_ME_INFO: Duration = Duration::from_secs(10);

/// Durée de validité d'un plafond RPM appris. Albert change ses quotas sans
/// préavis ; passé ce délai, la valeur est remise en jeu.
const PEREMPTION: Duration = Duration::from_secs(3600);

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

/// Bornes de vraisemblance d'un plafond TPM cité par un refus.
///
/// Un chiffre hors de ces bornes vient d'une phrase mal découpée, pas d'un
/// quota : le retenir bloquerait le modèle ou désarmerait le contrôle.
const TPM_VRAISEMBLABLE: std::ops::RangeInclusive<u64> = 1_000..=100_000_000;

/// Le refus invraisemblable n'est signalé qu'une fois : la reprise rejoue le
/// même corps à chaque tentative.
static SIGNALER_INVRAISEMBLABLE: std::sync::Once = std::sync::Once::new();

/// D'où vient un plafond retenu. Repris tel quel par la page d'état.
pub(super) const SOURCE_COMPTE: &str = "relevé sur le compte";
pub(super) const SOURCE_REFUS: &str = "cité par un refus";
pub(super) const SOURCE_TRAFIC: &str = "accepté par Albert";

/// Le compte en déclare plusieurs : c'est le plus bas, donc prudent et faux
/// pour les modèles mieux dotés.
pub(super) const SOURCE_PRUDENT: &str = "plus bas plafond du compte";

/// Posé à la main par `TPM_LIMITES`.
pub(super) const SOURCE_CONFIG: &str = "posé en configuration";

/// Les plafonds du compte, un par routeur, dans l'ordre des `router_id` :
/// identifiant, requêtes par minute, jetons par minute. `None` quand le routeur
/// ne déclare pas la grandeur ; sa place compte quand même, c'est le rang qui
/// rattache le quota au modèle.
pub(super) type QuotasRouteurs = Vec<(u64, Option<u32>, Option<u64>)>;

/// De quoi interroger le compte, sans dépendre du backend.
struct Compte {
    client: Client,
    url_base: String,
    cle: String,
    /// Le relevé n'a lieu qu'avec `TPM_LIMITES=auto`.
    auto: bool,
}

/// Un plafond retenu, avec d'où il vient et depuis quand.
///
/// La source et la date accompagnent la valeur jusqu'à la page d'état : un
/// chiffre relevé sur le compte et un chiffre lu dans un refus ne se lisent pas
/// pareil et un plafond posé il y a six heures se discute.
#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) valeur: u64,
    pub(super) source: &'static str,
    pub(super) depuis: Instant,
}

/// Un plafond par modèle, avec ses trois provenances.
///
/// Même chaîne pour les requêtes et pour les jetons : le refus l'emporte tant
/// qu'il est frais, sinon la valeur posée à la main, sinon celle déduite du
/// compte. Rien en dessous, l'appelant décide de son propre repli.
#[derive(Clone)]
pub(super) struct PlafondParModele {
    /// Appris d'un refus, périmé au bout d'une heure : Albert change ses quotas
    /// sans préavis.
    appris: Arc<Mutex<HashMap<String, Pose>>>,
    /// Déduit du compte par rang de création, recalculé à chaque relevé.
    compte: Arc<Mutex<HashMap<String, Pose>>>,
    /// Posé à la main, jamais périmé : c'est une correction délibérée.
    config: Arc<HashMap<String, Pose>>,
}

impl PlafondParModele {
    fn new(config: HashMap<String, u64>) -> Self {
        PlafondParModele {
            appris: Arc::new(Mutex::new(HashMap::new())),
            compte: Arc::new(Mutex::new(HashMap::new())),
            config: Arc::new(
                config
                    .into_iter()
                    .map(|(modele, valeur)| {
                        (
                            modele,
                            Pose {
                                valeur,
                                source: SOURCE_CONFIG,
                                depuis: Instant::now(),
                            },
                        )
                    })
                    .collect(),
            ),
        }
    }

    /// Le plafond qui décide pour ce modèle.
    pub(super) fn connu(&self, modele: &str) -> Option<u64> {
        self.pose(modele).map(|pose| pose.valeur)
    }

    fn pose(&self, modele: &str) -> Option<Pose> {
        let appris = self.appris.lock().ok().and_then(|table| {
            table
                .get(modele)
                .filter(|pose| pose.depuis.elapsed() < PEREMPTION)
                .copied()
        });
        appris.or_else(|| self.repli(modele))
    }

    /// Ce qui reste quand aucun refus frais ne parle.
    fn repli(&self, modele: &str) -> Option<Pose> {
        if let Some(pose) = self.config.get(modele) {
            return Some(*pose);
        }
        self.compte.lock().ok()?.get(modele).copied()
    }

    /// Retient la valeur citée par un refus. Rend vrai si elle est nouvelle.
    pub(super) fn retenir(&self, modele: &str, valeur: u64, grandeur: &str) -> bool {
        let Ok(mut table) = self.appris.lock() else {
            return false;
        };
        // Le repli compte comme connu : sans lui, un premier refus citant la
        // valeur du repli s'annoncerait comme un nouveau plafond.
        let repli = self.repli(modele);
        let connu = table
            .get(modele)
            .filter(|pose| pose.depuis.elapsed() < PEREMPTION)
            .copied()
            .or(repli)
            .map(|pose| pose.valeur);

        // Un refus qui contredit la déduction prouve qu'au moins un rang est
        // faux. Le refus l'emporte pour ce modèle ; le reste de la table est
        // probablement bon, on ne la jette pas.
        if let Some(pose) = repli {
            if pose.source == SOURCE_COMPTE && pose.valeur != valeur {
                tracing::warn!(
                    "⚠  Plafond {} déduit du compte contredit par un refus sur {} : {} contre {}",
                    grandeur,
                    modele,
                    pose.valeur,
                    valeur
                );
            }
        }
        table.insert(
            modele.to_string(),
            Pose {
                valeur,
                source: SOURCE_REFUS,
                depuis: Instant::now(),
            },
        );
        connu != Some(valeur)
    }

    /// Les plafonds qui décident, par modèle, pour la page d'état.
    pub(super) fn poses(&self) -> Vec<(String, Pose)> {
        let mut noms: Vec<String> = self.config.keys().cloned().collect();
        if let Ok(table) = self.compte.lock() {
            noms.extend(table.keys().cloned());
        }
        if let Ok(table) = self.appris.lock() {
            noms.extend(
                table
                    .iter()
                    .filter(|(_, pose)| pose.depuis.elapsed() < PEREMPTION)
                    .map(|(modele, _)| modele.clone()),
            );
        }
        noms.sort();
        noms.dedup();
        let mut poses: Vec<(String, Pose)> = noms
            .into_iter()
            .filter_map(|modele| self.pose(&modele).map(|pose| (modele, pose)))
            .collect();
        poses.sort_by(|a, b| a.0.cmp(&b.0));
        poses
    }

    /// Remplace la table déduite et annonce ce qui a changé. Le silence est
    /// voulu quand rien ne bouge : le relevé passe toutes les six heures.
    fn poser_compte(&self, deduits: Option<HashMap<String, u64>>, icone: &str, grandeur: &str) {
        let Ok(mut table) = self.compte.lock() else {
            return;
        };
        let ancien: HashMap<String, u64> = table
            .iter()
            .map(|(modele, pose)| (modele.clone(), pose.valeur))
            .collect();
        *table = deduits
            .unwrap_or_default()
            .into_iter()
            .map(|(modele, valeur)| {
                (
                    modele,
                    Pose {
                        valeur,
                        source: SOURCE_COMPTE,
                        depuis: Instant::now(),
                    },
                )
            })
            .collect();

        let nouveau: HashMap<String, u64> = table
            .iter()
            .map(|(modele, pose)| (modele.clone(), pose.valeur))
            .collect();
        if !table.is_empty() && nouveau != ancien {
            let mut lignes: Vec<String> = nouveau
                .iter()
                .map(|(modele, valeur)| format!("{}={}", modele, valeur))
                .collect();
            lignes.sort();
            tracing::info!(
                "{} Plafonds {} déduits du compte : {}",
                icone,
                grandeur,
                lignes.join(", ")
            );
        }
    }

    /// Vieillit le plafond appris au-delà de la péremption, pour les tests :
    /// l'horloge ne se remonte pas.
    #[cfg(test)]
    pub(super) fn perimer(&self, modele: &str) {
        let mut table = self.appris.lock().expect("verrou des plafonds");
        if let Some(pose) = table.get_mut(modele) {
            pose.depuis = pose
                .depuis
                .checked_sub(PEREMPTION + Duration::from_secs(1))
                .expect("horloge trop jeune pour le test");
        }
    }
}

/// Plafonds connus : celui du compte pour les jetons, ceux appris des refus
/// pour les requêtes.
#[derive(Clone)]
pub(super) struct Plafonds {
    /// Plafond de jetons commun, quand la déduction par rang n'a pas pu se
    /// faire : relevé du compte, plus bas plafond prudent, ou `TPM_LIMITES`.
    tpm: Arc<Mutex<Option<Pose>>>,
    /// Le plafond de requêtes par modèle. Le TPM prendra la même structure.
    rpm: PlafondParModele,
    /// Les deux moitiés du calcul : elles n'arrivent pas ensemble.
    routeurs: Arc<Mutex<QuotasRouteurs>>,
    modeles: Arc<Mutex<Vec<String>>>,
    /// Quotas journaliers, appris des refus eux aussi. Sans péremption : ils ne
    /// bougent qu'avec le compte, et un refus journalier est rare.
    rpd: Arc<Mutex<HashMap<String, Pose>>>,
    tpd: Arc<Mutex<HashMap<String, Pose>>>,
    compte: Arc<Compte>,
}

impl Plafonds {
    pub(super) fn new(
        client: Client,
        url_base: String,
        cle: String,
        auto: bool,
        rpm_config: HashMap<String, u32>,
    ) -> Self {
        Plafonds {
            tpm: Arc::new(Mutex::new(None)),
            rpm: PlafondParModele::new(
                rpm_config
                    .into_iter()
                    .map(|(modele, plafond)| (modele, plafond as u64))
                    .collect(),
            ),
            routeurs: Arc::new(Mutex::new(Vec::new())),
            modeles: Arc::new(Mutex::new(Vec::new())),
            rpd: Arc::new(Mutex::new(HashMap::new())),
            tpd: Arc::new(Mutex::new(HashMap::new())),
            compte: Arc::new(Compte {
                client,
                url_base,
                cle,
                auto,
            }),
        }
    }

    /// Vrai si le relevé automatique est demandé.
    pub(super) fn auto(&self) -> bool {
        self.compte.auto
    }

    /// Plafond de jetons relevé sur le compte ou `None` tant qu'il n'y en a
    /// pas.
    ///
    /// Une seule valeur pour tous les modèles : le compte donne un chiffre, pas
    /// la liste des modèles auxquels il s'applique.
    pub(super) fn tpm(&self) -> Option<u64> {
        self.tpm_pose().map(|pose| pose.valeur)
    }

    /// Le plafond de jetons avec sa provenance, pour la page d'état.
    pub(super) fn tpm_pose(&self) -> Option<Pose> {
        *self.tpm.lock().ok()?
    }

    /// Les plafonds de requêtes connus, par modèle, pour la page d'état.
    ///
    /// Même règle que [`Self::rpm_connu`] : le refus tant qu'il est frais,
    /// sinon `ALBERT_RPM`. La page montre ainsi la valeur qui décide.
    pub(super) fn rpm_poses(&self) -> Vec<(String, Pose)> {
        self.rpm.poses()
    }

    /// Pose un plafond de jetons sans passer par le compte, pour les tests.
    #[cfg(test)]
    pub(super) fn poser_tpm(&self, valeur: u64) {
        *self.tpm.lock().expect("verrou des plafonds") = Some(Pose {
            valeur,
            source: "posé en test",
            depuis: Instant::now(),
        });
    }

    /// Retient un plafond de jetons observé, à la hausse comme à la baisse.
    ///
    /// Remplace la valeur connue plutôt que de la borner : un refus dit ce
    /// qu'Albert applique maintenant, un appel accepté au-dessus du plafond
    /// prouve que la valeur connue est fausse. `source` nomme d'où vient le
    /// chiffre, pour la ligne de journal.
    pub(super) fn retenir_tpm(&self, valeur: u64, source: &'static str) {
        if !TPM_VRAISEMBLABLE.contains(&valeur) {
            SIGNALER_INVRAISEMBLABLE.call_once(|| {
                tracing::warn!(
                    "⚠  Plafond TPM invraisemblable ({}) {}, ignoré",
                    valeur,
                    source
                );
            });
            return;
        }

        let Ok(mut courant) = self.tpm.lock() else {
            return;
        };
        if courant.is_some_and(|pose| pose.valeur == valeur) {
            return;
        }
        tracing::warn!("📉 Plafond TPM fixé à {} jetons/min ({}).", valeur, source);
        *courant = Some(Pose {
            valeur,
            source,
            depuis: Instant::now(),
        });
    }

    /// Un relevé : lit `/v1/me/info` et retient le plafond s'il est unique.
    ///
    /// Limite connue : le compte rend ses limites par `router_id`, sans nom de
    /// modèle. Tant qu'il n'en déclare qu'une, la correspondance est inutile.
    /// Plusieurs valeurs, le proxy s'abstient plutôt que d'en attribuer une au
    /// hasard.
    pub(super) async fn resoudre_tpm(&self) {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return;
            }
        };

        let (retenu, source) = plafond_applicable(&declares);

        if source == SOURCE_PRUDENT && retenu.is_some() {
            tracing::warn!(
                "⚠  Le compte déclare plusieurs plafonds TPM {:?} sans nommer les modèles : \
                 le plus bas est appliqué à tous",
                declares
            );
        }

        let Ok(mut courant) = self.tpm.lock() else {
            return;
        };
        if courant.map(|pose| pose.valeur) != retenu {
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM relevé sur le compte : {} jetons/min pour tous les modèles",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu.map(|valeur| Pose {
                valeur,
                source,
                depuis: Instant::now(),
            });
        }
    }

    /// Plafonds TPM appliqués au compte, lus sur `/v1/me/info`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let url = crate::utils::joindre_url(&self.compte.url_base, "me/info");

        let corps = self
            .compte
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.compte.cle))
            .timeout(TIMEOUT_ME_INFO)
            .send()
            .await
            .context("Appel de /me/info")?
            .error_for_status()
            .context("Statut de /me/info")?
            .text()
            .await
            .context("Lecture de /me/info")?;

        // Un seul appel pour les deux lectures : les plafonds TPM, et les
        // plafonds RPM par routeur que `deduire_rpm` rattachera aux modèles.
        match quotas_par_routeur(&corps) {
            Ok(routeurs) => self.retenir_routeurs(routeurs),
            Err(e) => tracing::warn!("⚠  Plafonds RPM du compte illisibles : {:#}", e),
        }

        tpm_declares(&corps)
    }

    /// Retient un plafond RPM pour un modèle. Rend vrai si la valeur est
    /// nouvelle.
    pub(super) fn retenir_rpm(&self, modele: &str, plafond: u32) -> bool {
        self.rpm.retenir(modele, plafond as u64, "RPM")
    }

    /// Plafond RPM connu pour ce modèle.
    pub(super) fn rpm_connu(&self, modele: &str) -> Option<u32> {
        self.rpm.connu(modele).map(|valeur| valeur as u32)
    }

    /// Retient les routeurs du compte, puis recalcule les plafonds déduits.
    pub(super) fn retenir_routeurs(&self, routeurs: QuotasRouteurs) {
        if let Ok(mut cache) = self.routeurs.lock() {
            *cache = routeurs;
        }
        self.deduire_rpm();
    }

    /// Retient les modèles dans l'ordre de leur création, puis recalcule.
    pub(super) fn retenir_modeles(&self, modeles: Vec<String>) {
        if let Ok(mut cache) = self.modeles.lock() {
            *cache = modeles;
        }
        self.deduire_rpm();
    }

    /// Rattache les plafonds aux modèles dès que les deux moitiés sont là. Un
    /// désaccord de longueur vide la table : on retombe alors sur les refus.
    fn deduire_rpm(&self) {
        let (Ok(routeurs), Ok(modeles)) = (self.routeurs.lock(), self.modeles.lock()) else {
            return;
        };
        if routeurs.is_empty() || modeles.is_empty() {
            return;
        }

        let rpm = aligner(&routeurs, &modeles, |(_, rpm, _)| rpm.map(|v| v as u64));
        if rpm.is_none() {
            tracing::warn!(
                "⚠  {} routeur(s) sur le compte pour {} modèle(s) servi(s), plafonds RPM non déduits",
                routeurs.len(),
                modeles.len()
            );
        }

        // Le TPM déduit attend son lot : le portillon lit encore le plafond
        // commun, et poser la table sans le lire n'apprendrait rien.
        self.rpm.poser_compte(rpm, "🚦", "RPM");
    }

    /// Vieillit le plafond RPM appris pour ce modèle au-delà de la péremption,
    /// pour les tests : l'horloge ne se remonte pas.
    #[cfg(test)]
    pub(super) fn perimer_rpm(&self, modele: &str) {
        self.rpm.perimer(modele);
    }

    /// Retient un quota journalier. Rend vrai si la valeur est nouvelle.
    fn retenir_journalier(
        table: &Mutex<HashMap<String, Pose>>,
        modele: &str,
        plafond: u64,
    ) -> bool {
        let Ok(mut table) = table.lock() else {
            return false;
        };
        let connu = table.get(modele).map(|pose| pose.valeur);
        table.insert(
            modele.to_string(),
            Pose {
                valeur: plafond,
                source: SOURCE_REFUS,
                depuis: Instant::now(),
            },
        );
        connu != Some(plafond)
    }

    pub(super) fn retenir_rpd(&self, modele: &str, plafond: u64) -> bool {
        Self::retenir_journalier(&self.rpd, modele, plafond)
    }

    pub(super) fn retenir_tpd(&self, modele: &str, plafond: u64) -> bool {
        Self::retenir_journalier(&self.tpd, modele, plafond)
    }

    /// Les quotas journaliers connus, par modèle, pour la page d'état.
    fn journaliers(table: &Mutex<HashMap<String, Pose>>) -> Vec<(String, Pose)> {
        let Ok(table) = table.lock() else {
            return Vec::new();
        };
        let mut poses: Vec<(String, Pose)> = table
            .iter()
            .map(|(modele, pose)| (modele.clone(), *pose))
            .collect();
        poses.sort_by(|a, b| a.0.cmp(&b.0));
        poses
    }

    pub(super) fn rpd_poses(&self) -> Vec<(String, Pose)> {
        Self::journaliers(&self.rpd)
    }

    pub(super) fn tpd_poses(&self) -> Vec<(String, Pose)> {
        Self::journaliers(&self.tpd)
    }
}

/// Ce que `/v1/me/info` dit du compte : seules ses limites nous intéressent.
#[derive(serde::Deserialize)]
struct InfoCompte {
    limits: Vec<LimiteCompte>,
}

/// Une limite du compte. `value` est nul quand la limite n'est pas appliquée.
#[derive(serde::Deserialize)]
struct LimiteCompte {
    #[serde(rename = "type")]
    genre: String,
    value: Option<u64>,
    /// Le routeur auquel la limite s'applique. Le compte ne dit pas quel
    /// modèle c'est ; voir [`aligner`].
    #[serde(default)]
    router_id: u64,
}

/// Le plafond applicable à tous les modèles, s'il n'y en a qu'un.
///
/// Deux valeurs ou plus, aucune attribution n'est possible : le compte ne dit
/// pas quel routeur sert quel modèle.
pub(super) fn plafond_unique(declares: &[u64]) -> Option<u64> {
    match declares {
        [unique] => Some(*unique),
        _ => None,
    }
}

/// Le plafond à appliquer et d'où il vient.
///
/// Plusieurs plafonds et rien pour dire lequel va à quel modèle : le plus bas
/// ne fera jamais déborder le vrai. Il bride les modèles mieux dotés, mais un
/// contrôle trop serré coûte de l'attente là où l'absence de contrôle coûte des
/// 429.
pub(super) fn plafond_applicable(declares: &[u64]) -> (Option<u64>, &'static str) {
    match plafond_unique(declares) {
        Some(valeur) => (Some(valeur), SOURCE_COMPTE),
        None => (declares.iter().copied().min(), SOURCE_PRUDENT),
    }
}

/// Lit les plafonds du corps de `/me/info`, un par routeur, triés par id.
pub(super) fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut par_routeur: HashMap<u64, (Option<u32>, Option<u64>)> = HashMap::new();
    for limite in info.limits {
        let entree = par_routeur.entry(limite.router_id).or_insert((None, None));
        match limite.genre.as_str() {
            "rpm" => entree.0 = limite.value.map(|valeur| valeur as u32),
            "tpm" => entree.1 = limite.value,
            _ => {}
        }
    }

    let mut routeurs: QuotasRouteurs = par_routeur
        .into_iter()
        .map(|(id, (rpm, tpm))| (id, rpm, tpm))
        .collect();
    routeurs.sort_by_key(|(id, _, _)| *id);
    Ok(routeurs)
}

/// Rattache chaque plafond du compte à son modèle, par le rang : chez Albert un
/// modèle est un routeur et les `router_id` suivent l'ordre de création.
///
/// `None` si les longueurs diffèrent. Un routeur sans backend garde son quota
/// mais sort de `/v1/models` : un seul décalage donnerait à chaque modèle le
/// plafond du voisin.
pub(super) fn aligner<T: Copy>(
    routeurs: &QuotasRouteurs,
    modeles: &[String],
    grandeur: impl Fn(&(u64, Option<u32>, Option<u64>)) -> Option<T>,
) -> Option<HashMap<String, T>> {
    if routeurs.is_empty() || routeurs.len() != modeles.len() {
        return None;
    }

    Some(
        routeurs
            .iter()
            .zip(modeles)
            .filter_map(|(routeur, modele)| {
                grandeur(routeur).map(|valeur| (modele.clone(), valeur))
            })
            .collect(),
    )
}

/// Les plafonds TPM distincts déclarés par le compte, triés.
pub(super) fn tpm_declares(corps: &str) -> Result<Vec<u64>> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut valeurs: Vec<u64> = info
        .limits
        .into_iter()
        .filter(|limite| limite.genre == "tpm")
        .filter_map(|limite| limite.value)
        .collect();
    valeurs.sort_unstable();
    valeurs.dedup();
    Ok(valeurs)
}

/// Extrait le plafond de requêtes par minute cité par Albert dans un refus.
pub(super) fn rpm_cite(erreur: &str) -> Option<u32> {
    chiffre_avant(erreur, MOTIF_RPM)
}

/// Extrait le plafond de jetons d'entrée par minute cité par un refus.
pub(super) fn tpm_cite(erreur: &str) -> Option<u64> {
    chiffre_avant(erreur, MOTIF_TPM)
}

/// Extrait le plafond de requêtes par jour cité par un refus.
pub(super) fn rpd_cite(erreur: &str) -> Option<u64> {
    chiffre_avant(erreur, MOTIF_RPD)
}

/// Extrait le plafond de jetons par jour cité par un refus.
pub(super) fn tpd_cite(erreur: &str) -> Option<u64> {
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

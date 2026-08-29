//! # Plafond de jetons par minute
//!
//! Deux choses : relever sur le compte Albert le plafond de jetons d'entrée
//! par minute, et retenir la requête quand la fenêtre glissante mesurée par
//! [`crate::metriques`] l'atteint.
//!
//! Le contrôle n'existe qu'avec `TPM_LIMITES=auto`. Sans lui, le proxy envoie
//! comme avant et la couche de reprise encaisse les 429.

use super::AlbertBackend;
use crate::metriques::ReservationTpm;
use anyhow::{Context, Result};
use std::time::Duration;

/// Attente maximale avant l'envoi quand la fenêtre TPM est pleine.
///
/// Un peu plus que la fenêtre glissante de 60 s. À 20 s, la requête partait
/// vers un 429 certain et brûlait les quatre tentatives de reprise.
const ATTENTE_TPM_MAX: Duration = Duration::from_secs(65);

/// Intervalle du relevé des plafonds sur le compte.
///
/// Albert change ses quotas sans préavis. Six heures suffisent : le proxy sert
/// une machine, pas une flotte, et un plafond faux ne coûte au pire qu'une
/// attente de [`ATTENTE_TPM_MAX`] par requête.
const RELEVE_PLAFONDS: Duration = Duration::from_secs(6 * 3600);

/// Délai de l'appel à `/v1/me/info`, court : la réponse tient en un objet et
/// le relevé ne doit pas retarder le démarrage.
const TIMEOUT_ME_INFO: Duration = Duration::from_secs(10);

impl AlbertBackend {
    /// Relève le plafond sur le compte, puis recommence toutes les
    /// [`RELEVE_PLAFONDS`]. Ne fait rien hors du mode `auto`.
    ///
    /// Le relevé remplace une table écrite à la main : un chiffre recopié dans
    /// un `.env` vieillit sans le dire.
    pub fn surveiller_plafonds(&self) {
        if !self.config.tpm_auto {
            return;
        }

        let backend = self.clone();
        tokio::spawn(async move {
            loop {
                backend.resoudre_plafonds().await;
                tokio::time::sleep(RELEVE_PLAFONDS).await;
            }
        });
    }

    /// Un relevé : lit `/v1/me/info` et retient le plafond s'il est unique.
    ///
    /// Limite connue : le compte rend ses limites par `router_id`, sans nom de
    /// modèle. Tant qu'il n'en déclare qu'une, la correspondance est inutile.
    /// Plusieurs valeurs, le proxy s'abstient plutôt que d'en attribuer une au
    /// hasard.
    async fn resoudre_plafonds(&self) {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return;
            }
        };

        let retenu = plafond_unique(&declares);
        if retenu.is_none() && declares.len() > 1 {
            tracing::warn!(
                "⚠  Le compte déclare plusieurs plafonds TPM {:?} sans nommer les modèles, aucun contrôle appliqué",
                declares
            );
        }

        let Ok(mut courant) = self.tpm_releve.lock() else {
            return;
        };
        if *courant != retenu {
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM relevé sur le compte : {} jetons/min pour tous les modèles",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu;
        }
    }

    /// Plafond relevé sur le compte, ou `None` tant qu'il n'y en a pas.
    ///
    /// Une seule valeur pour tous les modèles : le compte donne un chiffre, pas
    /// la liste des modèles auxquels il s'applique.
    pub fn tpm_plafond(&self) -> Option<u64> {
        self.tpm_releve.lock().ok().and_then(|v| *v)
    }

    /// Retient la requête tant que la fenêtre TPM du modèle est pleine, puis
    /// prend sa place dans cette fenêtre.
    ///
    /// Un 429 coûte un aller-retour et un backoff plus long que l'attente
    /// réelle. Sans plafond connu, la méthode ne fait rien.
    ///
    /// Le garde rendu tient la place jusqu'à la fin de l'appel. L'appelant doit
    /// le garder en vie : le lâcher tout de suite rendrait la réservation avant
    /// même l'envoi, et la course reviendrait.
    pub(super) async fn attendre_place_tpm(&self, modele: &str, octets: usize) -> ReservationTpm {
        // Compteurs rangés sous le nom canonique, comme dans `journaliser`.
        let nom = self.fenetres.nom_canonique(modele);
        let nom = nom.as_deref().unwrap_or(modele);

        // Quatre octets par jeton, l'heuristique déjà retenue par
        // `/v1/messages/count_tokens`. Seul l'ordre de grandeur compte : la
        // place est rendue dès qu'Albert donne le compte réel.
        let estimation = (octets / 4) as u32;

        let Some(limite) = self.tpm_plafond() else {
            return self.metriques.reserver_tpm(nom, estimation);
        };

        // La place de la requête est retirée du plafond : attendre d'être sous
        // le plafond ne suffit pas, Albert compte aussi les jetons qui partent.
        // Une requête plus grosse que le plafond ne gagne rien à attendre.
        let Some(plafond_utile) = limite.checked_sub(estimation as u64) else {
            return self.metriques.reserver_tpm(nom, estimation);
        };
        let Some(attente) = self.metriques.attente_tpm(nom, plafond_utile) else {
            return self.metriques.reserver_tpm(nom, estimation);
        };

        if attente > ATTENTE_TPM_MAX {
            tracing::warn!(
                "⚠  Fenêtre TPM de {} pleine ({} jetons/min) pour encore {:.1} s, requête envoyée sans attendre",
                nom,
                limite,
                attente.as_secs_f32()
            );
            return self.metriques.reserver_tpm(nom, estimation);
        }

        tracing::info!(
            "⏳  Fenêtre TPM de {} pleine ({} jetons/min), attente de {:.1} s avant envoi",
            nom,
            limite,
            attente.as_secs_f32()
        );
        self.metriques.enregistrer_attente_tpm(attente);
        tokio::time::sleep(attente).await;

        // Réservation après l'attente, pas avant : la place se prend au moment
        // de partir, sinon elle pèserait sur la fenêtre pendant l'attente même.
        self.metriques.reserver_tpm(nom, estimation)
    }

    /// Plafonds TPM appliqués au compte, lus sur `/v1/me/info`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let url = crate::utils::joindre_url(&self.config.albert_api_url, "me/info");

        let corps = self
            .client
            .get(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(TIMEOUT_ME_INFO)
            .send()
            .await
            .context("Appel de /me/info")?
            .error_for_status()
            .context("Statut de /me/info")?
            .text()
            .await
            .context("Lecture de /me/info")?;

        tpm_declares(&corps)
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
}

/// Le plafond applicable à tous les modèles, s'il n'y en a qu'un.
///
/// Deux valeurs ou plus, aucune attribution n'est possible : le compte ne dit
/// pas quel routeur sert quel modèle.
fn plafond_unique(declares: &[u64]) -> Option<u64> {
    match declares {
        [unique] => Some(*unique),
        _ => None,
    }
}

/// Les plafonds TPM distincts déclarés par le compte, triés.
fn tpm_declares(corps: &str) -> Result<Vec<u64>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Le compte rend une limite par routeur et par type, `value` nul quand la
    /// limite ne s'applique pas. Seuls les plafonds TPM réels nous intéressent.
    #[test]
    fn les_plafonds_tpm_du_compte_sont_dedupliques() {
        let corps = r#"{
            "object": "userInfo",
            "limits": [
                {"router_id": 337, "type": "rpm", "value": 50},
                {"router_id": 337, "type": "tpm", "value": 246000},
                {"router_id": 339, "type": "tpm", "value": 246000},
                {"router_id": 342, "type": "tpm", "value": null},
                {"router_id": 420, "type": "tpm", "value": 128000}
            ]
        }"#;

        assert_eq!(tpm_declares(corps).unwrap(), vec![128000, 246000]);
    }

    #[test]
    fn un_corps_illisible_ne_donne_pas_de_plafond() {
        assert!(tpm_declares("pas du json").is_err());
    }

    /// Le compte n'associe pas ses plafonds aux modèles. Une valeur unique
    /// s'applique donc à tous, plusieurs ne s'appliquent à aucun.
    #[test]
    fn le_plafond_ne_s_applique_que_s_il_est_unique() {
        assert_eq!(plafond_unique(&[246000]), Some(246000));
        assert_eq!(plafond_unique(&[]), None);
        assert_eq!(plafond_unique(&[128000, 246000]), None);
    }

    /// En deçà de la fenêtre, l'attente est tronquée et la requête part vers
    /// un 429 certain.
    #[test]
    fn le_seuil_d_attente_couvre_la_fenetre_glissante() {
        assert!(ATTENTE_TPM_MAX >= crate::metriques::modeles::FENETRE_QUOTA);
    }

    /// Le cas relevé en charge : la fenêtre est sous le plafond, mais la
    /// requête qui part le dépasserait. Sans déduire sa propre place, elle
    /// partait vers un 429 qui arrivait en 100 ms.
    #[tokio::test(start_paused = true)]
    async fn la_requete_deduit_sa_propre_place_du_plafond() {
        let backend = AlbertBackend::new(super::super::tests::config_vers("http://127.0.0.1:1/v1"))
            .expect("backend");
        *backend.tpm_releve.lock().unwrap() = Some(246_000);

        backend
            .metriques
            .enregistrer_appel(crate::metriques::modeles::AppelAlbert {
                modele: "m",
                client: "test",
                jetons_entree: 191_000,
                jetons_sortie: 0,
                duree: Duration::from_secs(1),
                occupation_contexte_pct: None,
            });

        // 220 000 octets, soit 55 000 jetons estimés : 191 000 + 55 000 passe
        // le plafond, la requête doit attendre.
        let depart = tokio::time::Instant::now();
        let _garde = backend.attendre_place_tpm("m", 220_000).await;
        assert!(depart.elapsed() > Duration::from_secs(1));
    }
}

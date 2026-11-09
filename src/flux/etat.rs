//! L'état du relais, porté d'une itération à l'autre du flux : ce qui a déjà
//! été émis, ce qui est retenu et les événements que chaque tour produit.

use super::contrat::{Contexte, Emetteur, Evenement};
use super::{accumulateur::Accumulateur, amont::DecodeurSse, portillon};
use crate::sluicer::{annonce_visible, GardeAttente, CAUSE_LISSAGE};
use axum::http::StatusCode;
use bytes::Bytes;
use std::pin::Pin;
use std::time::Instant;

/// État du relais, porté d'une itération à l'autre du flux.
pub(super) struct EtatFlux<E> {
    pub corps: Pin<Box<dyn futures_util::Stream<Item = reqwest::Result<Bytes>> + Send>>,
    decodeur: DecodeurSse,
    accumulateur: Accumulateur,
    pub emetteur: E,
    pub contexte: Contexte,
    /// Vrai dès que l'événement d'ouverture a été émis.
    ouvert: bool,
    /// Faux dès qu'un marqueur d'appel d'outil complet a été vu : plus aucun
    /// texte ne sort, l'intercepteur décidera de son sort.
    portillon_ouvert: bool,
    texte_emis: usize,
    raisonnement_emis: usize,
    pub fini: bool,
    /// Octets de l'événement terminal, prêts mais retenus le temps que la
    /// fenêtre de quota rouvre pour la requête suivante.
    pub fin_retenue: Option<Vec<u8>>,
    /// Début de la retenue effective, pour en journaliser la durée réelle.
    depart_retenue: Option<Instant>,
    /// Inscrit la retenue au registre du sluicer le temps qu'elle dure.
    garde_retenue: Option<GardeAttente>,
    /// Fin prévue d'une retenue de lissage, posée une fois. Voir
    /// [`reste_retenue`].
    pub echeance_lissage: Option<tokio::time::Instant>,
}

/// Temps restant à retenir la fin de réponse, `None` pour la relâcher.
///
/// La fenêtre se recalcule à chaque tick, le lissage est une échéance posée une
/// fois : le recalculer rendrait une part neuve à chaque tour.
pub(super) fn reste_retenue(
    echeance: &mut Option<tokio::time::Instant>,
    demande: Option<(std::time::Duration, &'static str)>,
) -> Option<(std::time::Duration, &'static str)> {
    if let Some((reste, cause)) = demande {
        // Fenêtre RPM ou TPM : tout ce qui n'est pas le lissage.
        if cause != CAUSE_LISSAGE {
            return Some((reste, cause));
        }
    }

    let fin = match *echeance {
        Some(fin) => fin,
        None => {
            let (part, _) = demande?;
            let fin = tokio::time::Instant::now() + part;
            *echeance = Some(fin);
            fin
        }
    };

    let reste = fin.saturating_duration_since(tokio::time::Instant::now());
    (!reste.is_zero()).then_some((reste, CAUSE_LISSAGE))
}

impl<E: Emetteur> EtatFlux<E> {
    /// Ouvre le relais sur la réponse d'Albert, rien n'ayant encore été émis.
    pub fn nouveau(reponse_amont: reqwest::Response, emetteur: E, contexte: Contexte) -> Self {
        Self {
            corps: Box::pin(reponse_amont.bytes_stream()),
            decodeur: DecodeurSse::default(),
            accumulateur: Accumulateur::default(),
            emetteur,
            contexte,
            ouvert: false,
            portillon_ouvert: true,
            texte_emis: 0,
            raisonnement_emis: 0,
            fini: false,
            fin_retenue: None,
            depart_retenue: None,
            garde_retenue: None,
            echeance_lissage: None,
        }
    }

    /// Intègre un paquet d'octets et rend ce qui peut partir chez le client.
    pub fn progresser(&mut self, octets: &[u8]) -> Vec<u8> {
        let mut sortie = Vec::new();

        for chunk in self.decodeur.absorber(octets) {
            self.accumulateur.absorber(chunk);
        }

        // Le raisonnement précède la réponse, chez Albert comme chez Anthropic.
        // Le morceau est copié avant d'émettre : l'émetteur emprunte l'état de
        // façon exclusive, l'accumulateur ne peut pas rester emprunté pendant.
        let nouveau_raisonnement = {
            let (raisonnement, champ) = self.accumulateur.raisonnement();
            (raisonnement.len() > self.raisonnement_emis)
                .then(|| (raisonnement[self.raisonnement_emis..].to_string(), champ))
        };
        if let Some((morceau, champ)) = nouveau_raisonnement {
            self.raisonnement_emis += morceau.len();
            self.ouvrir(&mut sortie);
            self.emetteur
                .joindre_logprobs(self.accumulateur.prendre_logprobs(self.texte_emis));
            sortie.extend(self.emetteur.rendre(Evenement::Raisonnement {
                morceau: &morceau,
                champ,
            }));
        }

        if self.portillon_ouvert {
            let verdict = portillon::longueur_emissible(self.accumulateur.texte(), self.texte_emis);
            let limite = match verdict {
                portillon::Verdict::Emettre(limite) => limite,
                portillon::Verdict::Fermer(limite) => {
                    tracing::debug!(
                        "Appel d'outil détecté dans le texte : la suite du flux de texte est \
                         retenue, l'intercepteur tranchera sur la réponse complète."
                    );
                    self.portillon_ouvert = false;
                    limite
                }
            };

            if limite > self.texte_emis {
                let morceau = self.accumulateur.texte()[self.texte_emis..limite].to_string();
                self.texte_emis = limite;
                self.ouvrir(&mut sortie);
                self.emetteur
                    .joindre_logprobs(self.accumulateur.prendre_logprobs(limite));
                sortie.extend(self.emetteur.rendre(Evenement::Texte(&morceau)));
            }
        }

        // Une panne annoncée par Albert en plein flux coupe la réponse, comme une
        // erreur de transport : sans cela elle passerait pour une réponse finie.
        // Le texte déjà reçu part d'abord.
        if let Some(message) = self.decodeur.erreur.take() {
            sortie.extend(self.interrompre(&message));
        }

        sortie
    }

    /// Émet l'événement d'ouverture si ce n'est pas déjà fait.
    fn ouvrir(&mut self, sortie: &mut Vec<u8>) {
        if self.ouvert {
            return;
        }
        self.ouvert = true;
        let (id, modele, created) = self.accumulateur.identite();
        let (id, modele) = (id.to_string(), modele.to_string());
        sortie.extend(self.emetteur.rendre(Evenement::Debut {
            id: &id,
            modele: &modele,
            created,
        }));
    }

    /// Clôt le flux : correction, journalisation, dernier événement. C'est ici
    /// que le chemin streamé rejoint le chemin complet. L'événement terminal
    /// part dans `fin_retenue`, le spreader pouvant vouloir le retenir.
    pub fn clore(&mut self) -> Vec<u8> {
        let duree = self.contexte.debut.elapsed();

        // L'ouverture d'abord : une réponse qui n'est qu'un appel d'outil n'a
        // fait sortir aucun texte, donc rien n'a encore ouvert le message. Et
        // elle lit l'identité dans l'accumulateur, que la ligne suivante vide.
        let mut sortie = Vec::new();
        self.ouvrir(&mut sortie);

        // Ceux qui restent : texte retenu par le portillon, jeton d'arrêt.
        self.emetteur
            .joindre_logprobs(self.accumulateur.prendre_logprobs(usize::MAX));
        let jetons_factures = self.accumulateur.jetons_factures();
        let assemblee = std::mem::take(&mut self.accumulateur).en_reponse();
        let corrigee = match self
            .contexte
            .pipeline
            .apply(assemblee, &self.contexte.outils)
        {
            Ok(interception) => {
                self.contexte
                    .backend
                    .metriques()
                    .enregistrer_corrections(&self.contexte.client, &interception.corrections);
                interception.reponse
            }
            Err(erreur) => {
                // Le pipeline n'échoue que sur une réponse inexploitable. Le
                // client a déjà reçu du texte : mieux vaut clore proprement que
                // couper net. Rien à retenir, la conversation s'arrête là.
                tracing::error!("Pipeline de correction en échec sur un flux : {:#}", erreur);
                self.fini = true;
                sortie.extend(
                    self.emetteur
                        .rendre(Evenement::Erreur(&format!("{:#}", erreur))),
                );
                return sortie;
            }
        };

        self.contexte
            .backend
            .compter_outils(&self.contexte.modele_demande, &corrigee);

        self.contexte.backend.journaliser(
            &self.contexte.modele_demande,
            &self.contexte.client,
            &corrigee,
            duree,
            &self.contexte.place,
            jetons_factures,
        );

        self.fin_retenue = Some(self.emetteur.rendre(Evenement::Fin {
            reponse: &corrigee,
            texte_emis: self.texte_emis,
        }));
        sortie
    }

    /// Ouvre la retenue au premier tour où elle s'impose et rend la ligne à
    /// envoyer au client, vide dans le cas ordinaire. Elle part au début : sans
    /// elle le journal ne montre rien pendant toute la retenue.
    pub fn ouvrir_retenue(&mut self, reste: std::time::Duration, cause: &'static str) -> Vec<u8> {
        if let Some(garde) = &self.garde_retenue {
            // Le décompte de la page d'état suit la valeur du moment : la
            // fenêtre se recalcule, le lissage décroît vers son échéance.
            garde.ajuster(reste);
            return Vec::new();
        }
        self.depart_retenue = Some(Instant::now());
        self.garde_retenue = Some(self.contexte.backend.retenir_spreader(
            &self.contexte.place,
            cause,
            reste,
        ));
        tracing::info!(
            "🪣 [spreader] fin de réponse de {} retenue, {}, relâchement dans ~{:.0} s",
            self.contexte.modele_demande,
            cause,
            reste.as_secs_f32()
        );

        // Émise comme du texte de l'assistant, une seule fois et sans passer
        // par l'accumulateur : elle ne fait pas partie de la réponse d'Albert.
        match annonce_visible(self.contexte.backend.config.spreader_message, reste) {
            Some(ligne) => {
                // Journalisée : le client peut très bien recevoir la ligne sans
                // l'afficher et le journal tranche entre les deux.
                tracing::info!(
                    "🪣 [spreader] annonce envoyée au client, retenue prévue ~{:.0} s",
                    reste.as_secs_f32()
                );
                self.emetteur.rendre(Evenement::Texte(ligne))
            }
            None => Vec::new(),
        }
    }

    /// Relâche l'événement terminal et clôt le flux.
    pub fn relacher(&mut self) -> Vec<u8> {
        self.fini = true;
        self.garde_retenue = None;

        if let Some(depart) = self.depart_retenue {
            tracing::info!(
                "🪣 [spreader] fin de réponse de {} relâchée après {:.0} s",
                self.contexte.modele_demande,
                depart.elapsed().as_secs_f32()
            );
        }

        self.fin_retenue.take().unwrap_or_default()
    }

    /// Interrompt le flux après une erreur de transport. Rien n'est rattrapable
    /// à ce stade : la reprise ne joue qu'avant le premier octet envoyé.
    pub fn interrompre(&mut self, message: &str) -> Vec<u8> {
        self.fini = true;
        tracing::error!("Flux Albert interrompu : {}", message);
        self.contexte
            .backend
            .metriques()
            .enregistrer_erreur_client(StatusCode::BAD_GATEWAY.as_u16(), false);
        self.contexte
            .backend
            .compter_flux_coupe(&self.contexte.modele_demande, &self.contexte.place);
        self.emetteur.rendre(Evenement::Erreur(message))
    }
}

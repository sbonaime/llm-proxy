//! # Relais du flux d'Albert vers le client
//!
//! Le proxy demande la réponse à Albert en flux et la relaie au fil de l'eau,
//! au lieu de l'attendre entière pour la découper ensuite ([`crate::streaming::openai`]
//! et [`crate::streaming::anthropic`], qui restent le chemin de repli quand
//! `STREAM_ENABLED=false`).
//!
//! Le partage est le suivant : **le texte part en direct, les appels d'outils
//! partent à la fin.** Un client n'affiche pas un appel d'outil au fil de l'eau,
//! et les retenir permet de garder intact le pipeline de correction, qui
//! travaille sur une réponse complète. C'est aussi ce qui rend le portillon
//! nécessaire : Albert écrivant parfois ses appels d'outils dans le texte, il
//! faut retenir les quelques octets qui pourraient en ouvrir un.
//!
//! ```text
//! octets -> amont::DecodeurSse -> chunks -> accumulateur (réponse complète)
//!                                        -> portillon    (ce qui peut sortir)
//!                                        -> Emetteur     (protocole du client)
//! fin du flux : pipeline.apply(réponse) -> Evenement::Fin -> journaliser()
//! ```

mod accumulateur;
mod amont;
pub(crate) mod anthropic;
mod contrat;
pub(crate) mod openai;
mod portillon;
pub(crate) mod responses;

#[cfg(test)]
mod tests;

pub(crate) use contrat::{ChampRaisonnement, Contexte, Emetteur, Evenement};

use crate::sluicer::{annonce_visible, GardeAttente, CAUSE_FENETRE, CAUSE_LISSAGE, TICK_PING};
use accumulateur::Accumulateur;
use amont::DecodeurSse;
use axum::http::{header, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use futures_util::StreamExt;
use std::pin::Pin;
use std::time::Instant;

/// Construit la réponse HTTP streamée à partir de la réponse d'Albert.
pub(crate) fn relayer<E>(
    reponse_amont: reqwest::Response,
    emetteur: E,
    contexte: Contexte,
) -> Response
where
    E: Emetteur + Send + 'static,
{
    let etat = EtatFlux {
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
    };

    let flux = futures_util::stream::unfold(etat, |mut etat| async move {
        loop {
            if etat.fini {
                return None;
            }

            // La fin est prête mais le quota ne l'est pas : on la retient en
            // faisant signe. Ce qui reste à attendre est repris à chaque tour.
            if etat.fin_retenue.is_some() {
                let demande = etat.contexte.backend.retenue(&etat.contexte.place);
                match reste_retenue(&mut etat.echeance_lissage, demande) {
                    Some((reste, cause)) => {
                        // L'annonce part avant le premier ping, sinon le client
                        // patiente quinze secondes avant de la lire.
                        let annonce = etat.ouvrir_retenue(reste, cause);
                        if !annonce.is_empty() {
                            return Some((Ok(annonce.into()), etat));
                        }
                        tokio::time::sleep(reste.min(TICK_PING)).await;
                        let ping = etat.emetteur.rendre(Evenement::Ping);
                        return Some((Ok::<Bytes, std::convert::Infallible>(ping.into()), etat));
                    }
                    None => {
                        let fin = etat.relacher();
                        return Some((Ok(fin.into()), etat));
                    }
                }
            }

            match etat.corps.next().await {
                Some(Ok(octets)) => {
                    let sortie = etat.progresser(&octets);
                    // Un paquet peut n'apporter que du texte retenu : dans ce
                    // cas rien ne sort et on attend le suivant, plutôt que
                    // d'émettre un morceau vide.
                    if !sortie.is_empty() {
                        return Some((Ok::<Bytes, std::convert::Infallible>(sortie.into()), etat));
                    }
                }
                Some(Err(erreur)) => {
                    let sortie = etat.interrompre(&erreur.to_string());
                    return Some((Ok(sortie.into()), etat));
                }
                None => {
                    let sortie = etat.clore();
                    // Rien à dire tout de suite : l'ouverture avait déjà eu
                    // lieu et le texte est déjà parti. On passe à la retenue
                    // sans envoyer un morceau vide.
                    if sortie.is_empty() {
                        continue;
                    }
                    return Some((Ok(sortie.into()), etat));
                }
            }
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .body(axum::body::Body::from_stream(flux))
        // Les en-têtes sont tous constants : la construction ne peut échouer.
        .expect("réponse SSE toujours constructible")
}

/// État du relais, porté d'une itération à l'autre du flux.
struct EtatFlux<E> {
    corps: Pin<Box<dyn futures_util::Stream<Item = reqwest::Result<Bytes>> + Send>>,
    decodeur: DecodeurSse,
    accumulateur: Accumulateur,
    emetteur: E,
    contexte: Contexte,
    /// Vrai dès que l'événement d'ouverture a été émis.
    ouvert: bool,
    /// Faux dès qu'un marqueur d'appel d'outil complet a été vu : plus aucun
    /// texte ne sort, l'intercepteur décidera de son sort.
    portillon_ouvert: bool,
    texte_emis: usize,
    raisonnement_emis: usize,
    fini: bool,
    /// Octets de l'événement terminal, prêts mais retenus le temps que la
    /// fenêtre de quota rouvre pour la requête suivante.
    fin_retenue: Option<Vec<u8>>,
    /// Début de la retenue effective, pour en journaliser la durée réelle.
    depart_retenue: Option<Instant>,
    /// Inscrit la retenue au registre du sluicer le temps qu'elle dure.
    garde_retenue: Option<GardeAttente>,
    /// Fin prévue d'une retenue de lissage, posée une fois. Voir
    /// [`reste_retenue`].
    echeance_lissage: Option<tokio::time::Instant>,
}

/// Temps restant à retenir la fin de réponse, `None` pour la relâcher.
///
/// La fenêtre se recalcule à chaque tick : elle évite un refus, sa valeur du
/// moment fait foi. Le lissage, lui, est une échéance posée une fois. Le
/// recalculer rendrait une part neuve à chaque tour et la retenue ne finirait
/// qu'avec la fenêtre, ce qui est justement la pause qu'il doit éviter.
fn reste_retenue(
    echeance: &mut Option<tokio::time::Instant>,
    demande: Option<(std::time::Duration, &'static str)>,
) -> Option<(std::time::Duration, &'static str)> {
    if let Some((reste, cause)) = demande {
        if cause == CAUSE_FENETRE {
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
    /// Intègre un paquet d'octets et rend ce qui peut partir chez le client.
    fn progresser(&mut self, octets: &[u8]) -> Vec<u8> {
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
                sortie.extend(self.emetteur.rendre(Evenement::Texte(&morceau)));
            }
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

    /// Clôt le flux : correction des appels d'outils, journalisation, dernier
    /// événement. C'est ici que le chemin streamé rejoint le chemin complet.
    ///
    /// Rend ce qui part tout de suite ; l'événement terminal est mis de côté
    /// dans `fin_retenue`, le spreader pouvant vouloir le retenir. Le retenir
    /// d'un bloc, texte restant et appels d'outils compris, ne prive le client
    /// de rien : il ne peut rien en faire avant d'avoir la fin.
    fn clore(&mut self) -> Vec<u8> {
        let duree = self.contexte.debut.elapsed();

        // L'ouverture d'abord : une réponse qui n'est qu'un appel d'outil n'a
        // fait sortir aucun texte, donc rien n'a encore ouvert le message. Et
        // elle lit l'identité dans l'accumulateur, que la ligne suivante vide.
        let mut sortie = Vec::new();
        self.ouvrir(&mut sortie);

        let assemblee = std::mem::take(&mut self.accumulateur).en_reponse();
        let corrigee = match self.contexte.pipeline.apply(assemblee) {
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
        );

        self.fin_retenue = Some(self.emetteur.rendre(Evenement::Fin {
            reponse: &corrigee,
            texte_emis: self.texte_emis,
        }));
        sortie
    }

    /// Ouvre la retenue au premier tour où elle s'impose.
    ///
    /// La ligne part au début et non à la fin : sans elle, le journal en direct
    /// ne montre rien pendant toute la retenue, qui est justement le moment où
    /// le lecteur se demande ce que le proxy fabrique.
    /// Rend la ligne à envoyer au client, vide dans le cas ordinaire.
    fn ouvrir_retenue(&mut self, reste: std::time::Duration, cause: &str) -> Vec<u8> {
        if let Some(garde) = &self.garde_retenue {
            // Le décompte de la page d'état suit la valeur du moment : la
            // fenêtre se recalcule, le lissage décroît vers son échéance.
            garde.ajuster(reste);
            return Vec::new();
        }
        self.depart_retenue = Some(Instant::now());
        self.garde_retenue = Some(
            self.contexte
                .backend
                .retenir_spreader(&self.contexte.modele_demande, reste),
        );
        tracing::info!(
            "🪣 [spreader] fin de réponse de {} retenue, {}, relâchement dans ~{:.0} s",
            self.contexte.modele_demande,
            cause,
            reste.as_secs_f32()
        );

        // Émise comme du texte de l'assistant, une seule fois, et sans passer
        // par l'accumulateur : elle ne fait pas partie de la réponse d'Albert.
        match annonce_visible(self.contexte.backend.spreader_message(), reste) {
            Some(ligne) => {
                // Journalisée : le client peut très bien recevoir la ligne sans
                // l'afficher, et le journal tranche entre les deux.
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
    fn relacher(&mut self) -> Vec<u8> {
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

    /// Interrompt le flux après une erreur de transport.
    ///
    /// Rien n'est rattrapable à ce stade : les octets déjà envoyés sont partis,
    /// et la couche de reprise ne joue qu'avant le premier d'entre eux.
    fn interrompre(&mut self, message: &str) -> Vec<u8> {
        self.fini = true;
        tracing::error!("Flux Albert interrompu : {}", message);
        self.contexte
            .backend
            .metriques()
            .enregistrer_erreur_client(StatusCode::BAD_GATEWAY.as_u16(), false);
        self.emetteur.rendre(Evenement::Erreur(message))
    }
}
